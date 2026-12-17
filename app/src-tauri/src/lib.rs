mod audio;
mod awake;
mod commands;
mod export;
mod menu;
mod osc_in;
mod settings;
mod video;

use tauri::Manager;

pub fn run() {
    let mut builder = tauri::Builder::default();
    // Windows and Linux keep their bare window: a menu there would add a menu bar.
    if cfg!(target_os = "macos") {
        builder = builder
            .menu(menu::macos_menu)
            .on_menu_event(menu::on_menu_event);
    }
    let app = builder
        .plugin(tauri_plugin_dialog::init())
        .manage(video::VideoTable::default())
        .register_asynchronous_uri_scheme_protocol(video::SCHEME, |context, request, responder| {
            let app = context.app_handle().clone();
            // Off the webview's thread: a part of a video is a disk read.
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(app.state::<video::VideoTable>().respond(&request));
            });
        })
        .setup(|app| {
            let handle = app.handle();
            let settings = commands::config_dir(handle)
                .map(|dir| settings::load(&dir))
                .unwrap_or_default();
            audio::start(handle, settings);
            app.manage(export::AudioExports::default());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::project_open,
            commands::project_save,
            commands::project_backup,
            commands::backup_folder,
            commands::media_analyze,
            commands::media_scan_ltc,
            commands::table_read,
            commands::table_write,
            commands::templates_list,
            commands::template_load,
            commands::template_save,
            commands::settings_load,
            commands::settings_save,
            audio::audio_devices,
            audio::midi_ports,
            audio::network_interfaces,
            audio::engine_status,
            audio::engine_levels,
            audio::transport_load,
            audio::transport_play,
            audio::transport_pause,
            audio::transport_seek,
            audio::transport_return_to_start,
            audio::transport_set_next,
            export::audio_export,
            export::audio_export_cancel,
            video::video_serve,
            video::video_unserve,
        ])
        .build(tauri::generate_context!())
        .expect("Cuebo could not start");
    app.run(|app, event| {
        if let tauri::RunEvent::Exit = event {
            if let Some(host) = app.try_state::<audio::AudioHost>() {
                host.shutdown();
            }
        }
    });
}
