use crate::db::{self, AlarmDto, ClickerConfig, Db, DeviceSummary};
use crate::timesync::TimeSync;
use rumqttd::{Broker, Config, ConnectionSettings, Notification, RouterConfig, ServerSettings};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};

pub const BROKER_PORT: u16 = 1883;
const TOPIC_PREFIX: &str = "clicker";

fn topic_config_set(device_id: &str) -> String {
    format!("{TOPIC_PREFIX}/{device_id}/config/set")
}
fn topic_sync(device_id: &str) -> String {
    format!("{TOPIC_PREFIX}/{device_id}/sync")
}
fn topic_time_resp(device_id: &str) -> String {
    format!("{TOPIC_PREFIX}/{device_id}/timeresp")
}

/// Splits a topic like "clicker/<id>/status" into (device_id, suffix).
fn parse_topic(topic: &str) -> Option<(&str, &str)> {
    let rest = topic.strip_prefix(TOPIC_PREFIX)?.strip_prefix('/')?;
    let (device_id, suffix) = rest.split_once('/')?;
    Some((device_id, suffix))
}

pub struct MqttState {
    pub link_tx: Mutex<rumqttd::local::LinkTx>,
}

fn build_broker_config() -> Config {
    let mut v4 = HashMap::new();
    v4.insert(
        "mqtt".to_string(),
        ServerSettings {
            name: "mqtt-v4".to_string(),
            listen: SocketAddr::from(([0, 0, 0, 0], BROKER_PORT)),
            tls: None,
            next_connection_delay_ms: 0,
            connections: ConnectionSettings {
                connection_timeout_ms: 60000,
                max_payload_size: 20480,
                max_inflight_count: 100,
                auth: None,
                external_auth: None,
                dynamic_filters: false,
            },
        },
    );

    Config {
        id: 0,
        router: RouterConfig {
            max_connections: 100,
            max_outgoing_packet_count: 200,
            max_segment_size: 104_857_600,
            max_segment_count: 10,
            custom_segment: None,
            initialized_filters: None,
            shared_subscriptions_strategy: Default::default(),
        },
        v4: Some(v4),
        v5: None,
        ws: None,
        cluster: None,
        console: None,
        bridge: None,
        prometheus: None,
        metrics: None,
    }
}

/// Starts the embedded MQTT broker on a background thread, opens two local
/// links (one for outgoing commands from the frontend, one dedicated to
/// listening for any device's status/events and answering config requests),
/// and returns the state to be managed by Tauri.
pub fn start(app: &AppHandle, db: Db, time_sync: Arc<TimeSync>) -> MqttState {
    let config = build_broker_config();
    let mut broker = Broker::new(config);

    let (command_tx, _command_rx) = broker
        .link("tauri-commands")
        .expect("failed to create command link");
    let (mut responder_tx, mut responder_rx) = broker
        .link("tauri-responder")
        .expect("failed to create responder link");

    std::thread::spawn(move || {
        if let Err(e) = broker.start() {
            eprintln!("MQTT broker stopped with error: {e:?}");
        }
    });

    responder_tx
        .subscribe(format!("{TOPIC_PREFIX}/+/status"))
        .expect("failed to subscribe");
    responder_tx
        .subscribe(format!("{TOPIC_PREFIX}/+/event"))
        .expect("failed to subscribe");
    responder_tx
        .subscribe(format!("{TOPIC_PREFIX}/+/config/request"))
        .expect("failed to subscribe");
    responder_tx
        .subscribe(format!("{TOPIC_PREFIX}/+/timereq"))
        .expect("failed to subscribe");

    let app_handle = app.clone();
    let db_for_thread = db.clone();
    let time_sync_thread = time_sync.clone();

    std::thread::spawn(move || loop {
        match responder_rx.recv() {
            Ok(Some(Notification::Forward(forward))) => {
                let topic = String::from_utf8_lossy(&forward.publish.topic).to_string();
                let payload = String::from_utf8_lossy(&forward.publish.payload).to_string();

                let Some((device_id, suffix)) = parse_topic(&topic) else {
                    continue;
                };

                match suffix {
                    "config/request" => {
                        let conn = db_for_thread.0.lock().unwrap();
                        db::ensure_device(&conn, device_id);
                        let mut cfg = db::get_config(&conn, device_id);
                        drop(conn);
                        cfg.wifi_ssid = Some(cfg.wifi_ssid.unwrap_or_default());
                        cfg.wifi_password = Some(cfg.wifi_password.unwrap_or_default());
                        if let Ok(json) = serde_json::to_string(&cfg) {
                            if responder_tx.publish(topic_config_set(device_id), json).is_ok() {
                                let conn = db_for_thread.0.lock().unwrap();
                                db::mark_config_delivered(&conn, device_id);
                            }
                        }
                    }
                    "timereq" => {
                        // Cristian's algorithm: echo the device's seq with true
                        // (NTP-corrected) epoch millis, read as late as possible so
                        // the device's RTT/2 estimate lands on the true "now".
                        // Correcting here means every device sync targets real time,
                        // not this PC's possibly-wrong clock.
                        let seq = serde_json::from_str::<serde_json::Value>(&payload)
                            .ok()
                            .and_then(|v| v.get("seq").and_then(|s| s.as_u64()))
                            .unwrap_or(0);
                        let reply = format!(
                            "{{\"seq\":{},\"pcMs\":{}}}",
                            seq,
                            time_sync_thread.corrected_now_ms()
                        );
                        let _ = responder_tx.publish(topic_time_resp(device_id), reply);
                    }
                    "status" => {
                        {
                            let conn = db_for_thread.0.lock().unwrap();
                            db::touch_device(&conn, device_id);
                        }
                        if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&payload) {
                            v["deviceId"] = serde_json::Value::String(device_id.to_string());
                            let _ = app_handle.emit("device-status", v.to_string());
                        }
                    }
                    "event" => {
                        if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&payload) {
                            v["deviceId"] = serde_json::Value::String(device_id.to_string());
                            let _ = app_handle.emit("device-event", v.to_string());
                        }
                    }
                    _ => {}
                }
            }
            Ok(Some(_)) => {}
            Ok(None) => {}
            Err(e) => {
                eprintln!("MQTT local link error: {e:?}");
                break;
            }
        }
    });

    MqttState {
        link_tx: Mutex::new(command_tx),
    }
}

/// Publishes the full stored config for a device and, if the device is
/// currently online, marks it delivered. WiFi fields are normalized to empty
/// strings (never null) so the firmware also applies a *cleared* network.
fn push_config(db: &Db, tx: &mut rumqttd::local::LinkTx, device_id: &str) -> Result<(), String> {
    let mut cfg = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        db::get_config(&conn, device_id)
    };
    cfg.wifi_ssid = Some(cfg.wifi_ssid.unwrap_or_default());
    cfg.wifi_password = Some(cfg.wifi_password.unwrap_or_default());

    let json = serde_json::to_string(&cfg).map_err(|e| e.to_string())?;
    tx.publish(topic_config_set(device_id), json)
        .map_err(|e| e.to_string())?;

    // A connected device is subscribed to config/set, so the publish above
    // reaches it immediately. An offline one will request the config itself
    // on reconnect, which marks delivery in the responder thread.
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    if db::recently_seen(&conn, device_id, 10) {
        db::mark_config_delivered(&conn, device_id);
    }
    Ok(())
}

#[tauri::command]
pub fn list_devices(db: tauri::State<Db>) -> Vec<DeviceSummary> {
    let conn = db.0.lock().unwrap();
    db::list_devices(&conn)
}

/// This app instance's unique ID (shown in the header so several apps running
/// on one network can be told apart).
#[tauri::command]
pub fn instance_id(db: tauri::State<Db>) -> String {
    let conn = db.0.lock().unwrap();
    db::get_or_create_instance_id(&conn)
}

#[tauri::command]
pub fn get_config(db: tauri::State<Db>, device_id: String) -> ClickerConfig {
    let conn = db.0.lock().unwrap();
    db::get_config(&conn, &device_id)
}

#[tauri::command]
pub fn save_config(
    db: tauri::State<Db>,
    mqtt: tauri::State<MqttState>,
    device_id: String,
    utc_offset_minutes: i32,
    alarm: AlarmDto,
    click_count: u16,
    click_delay_ms: u16,
    use_enter: bool,
) -> Result<(), String> {
    let cfg = ClickerConfig {
        utc_offset_minutes,
        alarm,
        click_count: click_count.clamp(1, 100),
        click_delay_ms: click_delay_ms.min(5000),
        use_enter,
        // WiFi is managed separately (set_wifi); save_config never touches it.
        wifi_ssid: None,
        wifi_password: None,
    };

    {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        db::save_config(&conn, &device_id, &cfg);
    }

    let mut tx = mqtt.link_tx.lock().map_err(|e| e.to_string())?;
    push_config(&db, &mut tx, &device_id)
}

#[tauri::command]
pub fn set_wifi(
    db: tauri::State<Db>,
    mqtt: tauri::State<MqttState>,
    device_id: String,
    ssid: String,
    password: String,
) -> Result<(), String> {
    {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        db::set_wifi(&conn, &device_id, ssid.trim(), &password);
    }
    let mut tx = mqtt.link_tx.lock().map_err(|e| e.to_string())?;
    push_config(&db, &mut tx, &device_id)
}

/// Pushes true (NTP-corrected) time in epoch milliseconds to the device so it
/// can set its clock to match real time, then follow up with its own RTT burst.
#[tauri::command]
pub fn force_sync(
    mqtt: tauri::State<MqttState>,
    time_sync: tauri::State<Arc<TimeSync>>,
    device_id: String,
) -> Result<(), String> {
    let payload = format!("{{\"epochMs\":{}}}", time_sync.corrected_now_ms());
    let mut tx = mqtt.link_tx.lock().map_err(|e| e.to_string())?;
    tx.publish(topic_sync(&device_id), payload)
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Syncs every currently-online device to true time in one shot. Returns how
/// many devices were pushed. Each publish re-reads the corrected clock so all
/// devices land on the same "now".
#[tauri::command]
pub fn force_sync_all(
    db: tauri::State<Db>,
    mqtt: tauri::State<MqttState>,
    time_sync: tauri::State<Arc<TimeSync>>,
) -> Result<usize, String> {
    let ids: Vec<String> = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        db::list_devices(&conn)
            .into_iter()
            .filter(|d| db::recently_seen(&conn, &d.id, 15))
            .map(|d| d.id)
            .collect()
    };
    let mut tx = mqtt.link_tx.lock().map_err(|e| e.to_string())?;
    let mut count = 0;
    for id in &ids {
        let payload = format!("{{\"epochMs\":{}}}", time_sync.corrected_now_ms());
        if tx.publish(topic_sync(id), payload).is_ok() {
            count += 1;
        }
    }
    Ok(count)
}

#[tauri::command]
pub fn set_selected(
    db: tauri::State<Db>,
    discovery: tauri::State<crate::discovery::Discovery>,
    device_id: String,
    selected: bool,
) -> Result<(), String> {
    let owned = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        db::set_selected(&conn, &device_id, selected);
        // Selected devices are the ones this app owns and advertises over mDNS.
        db::owned_device_ids(&conn)
    };
    discovery.update_owned(&owned);
    Ok(())
}

#[tauri::command]
pub fn rename_device(db: tauri::State<Db>, device_id: String, name: String) -> Result<(), String> {
    let conn = db.0.lock().unwrap();
    db::rename_device(&conn, &device_id, &name);
    Ok(())
}

#[tauri::command]
pub fn delete_device(db: tauri::State<Db>, device_id: String) -> Result<(), String> {
    let conn = db.0.lock().unwrap();
    db::delete_device(&conn, &device_id);
    Ok(())
}
