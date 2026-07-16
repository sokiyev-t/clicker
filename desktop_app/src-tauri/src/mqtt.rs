use crate::db::{self, AlarmDto, ClickerConfig, Db, DeviceSummary};
use rumqttd::{Broker, Config, ConnectionSettings, Notification, RouterConfig, ServerSettings};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter};

pub const BROKER_PORT: u16 = 1883;
const TOPIC_PREFIX: &str = "clicker";

fn topic_config_set(device_id: &str) -> String {
    format!("{TOPIC_PREFIX}/{device_id}/config/set")
}
fn topic_sync(device_id: &str) -> String {
    format!("{TOPIC_PREFIX}/{device_id}/sync")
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
pub fn start(app: &AppHandle, db: Db) -> MqttState {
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

    let app_handle = app.clone();
    let db_for_thread = db.clone();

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
                        let cfg = db::get_config(&conn, device_id);
                        drop(conn);
                        if let Ok(json) = serde_json::to_string(&cfg) {
                            let _ = responder_tx.publish(topic_config_set(device_id), json);
                        }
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

#[tauri::command]
pub fn list_devices(db: tauri::State<Db>) -> Vec<DeviceSummary> {
    let conn = db.0.lock().unwrap();
    db::list_devices(&conn)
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
) -> Result<(), String> {
    let cfg = ClickerConfig {
        utc_offset_minutes,
        alarm,
        click_count: click_count.clamp(1, 100),
        click_delay_ms: click_delay_ms.min(5000),
    };

    {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        db::save_config(&conn, &device_id, &cfg);
    }

    let json = serde_json::to_string(&cfg).map_err(|e| e.to_string())?;
    let mut tx = mqtt.link_tx.lock().map_err(|e| e.to_string())?;
    tx.publish(topic_config_set(&device_id), json)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn force_sync(mqtt: tauri::State<MqttState>, device_id: String) -> Result<(), String> {
    let mut tx = mqtt.link_tx.lock().map_err(|e| e.to_string())?;
    tx.publish(topic_sync(&device_id), "1")
        .map_err(|e| e.to_string())?;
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
