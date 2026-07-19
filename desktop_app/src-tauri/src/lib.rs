mod db;
mod discovery;
mod mqtt;
mod timesync;

use std::sync::Arc;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let database = db::init(&app.handle());

            // NTP-disciplined time source: the app measures how far this PC's
            // clock is from true time and keeps it fresh in the background, so
            // devices can be synced to real time even if the host clock is off.
            let time_sync = Arc::new(timesync::TimeSync::default());
            {
                let ts = time_sync.clone();
                std::thread::spawn(move || loop {
                    timesync::refresh(&ts);
                    std::thread::sleep(std::time::Duration::from_secs(30));
                });
            }

            let mqtt_state = mqtt::start(&app.handle(), database.clone(), time_sync.clone());

            // This app's mDNS identity + the devices it currently owns (selected).
            let (instance_id, owned) = {
                let conn = database.0.lock().unwrap();
                (
                    db::get_or_create_instance_id(&conn),
                    db::owned_device_ids(&conn),
                )
            };
            match discovery::advertise_broker(mqtt::BROKER_PORT, instance_id, &owned) {
                Ok(d) => {
                    app.manage(d);
                }
                Err(e) => eprintln!("mDNS advertise failed: {e:?}"),
            }

            app.manage(database);
            app.manage(mqtt_state);
            app.manage(time_sync);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            mqtt::list_devices,
            mqtt::instance_id,
            mqtt::get_config,
            mqtt::save_config,
            mqtt::force_sync,
            mqtt::force_sync_all,
            mqtt::set_selected,
            mqtt::set_wifi,
            mqtt::rename_device,
            mqtt::delete_device,
            timesync::time_status,
            timesync::time_refresh
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
