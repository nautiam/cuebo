mod commands;
mod settings;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            commands::project_open,
            commands::project_save,
            commands::media_analyze,
            commands::settings_load,
            commands::settings_save,
        ])
        .run(tauri::generate_context!())
        .expect("Cuebo could not start");
}
