mod db;
mod mqtt;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let database = db::init(&app.handle());
            let mqtt_state = mqtt::start(&app.handle(), database.clone());
            app.manage(database);
            app.manage(mqtt_state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            mqtt::list_devices,
            mqtt::get_config,
            mqtt::save_config,
            mqtt::force_sync,
            mqtt::rename_device,
            mqtt::delete_device
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
