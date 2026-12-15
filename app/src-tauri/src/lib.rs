mod commands;
mod menu;
mod settings;

pub fn run() {
    let mut builder = tauri::Builder::default();
    // Windows and Linux keep their bare window: a menu there would add a menu bar.
    if cfg!(target_os = "macos") {
        builder = builder
            .menu(menu::macos_menu)
            .on_menu_event(menu::on_menu_event);
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            commands::project_open,
            commands::project_save,
            commands::project_backup,
            commands::backup_folder,
            commands::media_analyze,
            commands::table_read,
            commands::table_write,
            commands::templates_list,
            commands::template_load,
            commands::template_save,
            commands::settings_load,
            commands::settings_save,
        ])
        .run(tauri::generate_context!())
        .expect("Cuebo could not start");
}
