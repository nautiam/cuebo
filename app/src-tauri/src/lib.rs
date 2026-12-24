mod audio;
mod awake;
#[cfg(test)]
mod bundle;
mod commands;
mod eos;
mod export;
mod log;
mod main_window;
mod menu;
mod meter;
mod opened;
mod osc_in;
mod post;
mod settings;
mod socket;
mod video;

use std::path::Path;

use tauri::utils::config::Csp;
use tauri::Manager;

pub fn run() {
    log::on_panic();
    // The first plugin, as its docs ask, so it runs before any other.
    let mut builder =
        tauri::Builder::default().plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            main_window::bring_to_front(app);
            opened::request(app, opened::projects_in_args(&argv, Path::new(&cwd)));
        }));
    // Windows and Linux keep their bare window: a menu there would add a menu bar.
    if cfg!(target_os = "macos") {
        builder = builder
            .menu(menu::macos_menu)
            .on_menu_event(menu::on_menu_event);
    }
    let videos = video::VideoTable::default();
    let mut context = tauri::generate_context!();
    match video::server::start(videos.clone(), Default::default()) {
        // The policy is read when the window opens, so it can name the one port in use.
        Ok(origin) => {
            if let Some(csp) = context.config_mut().app.security.csp.as_mut() {
                *csp = Csp::Policy(video::allow_media_from(&csp.to_string(), &origin));
            }
        }
        Err(error) => log::line(format_args!(
            "Cuebo could not start the video server: {error}"
        )),
    }
    let app = builder
        .plugin(tauri_plugin_dialog::init())
        .manage(videos)
        .manage(video::window::VideoFeedState::default())
        .manage(meter::MeterWatch::default())
        .manage(opened::Requested::default())
        .on_window_event(|window, event| {
            video::window::on_window_event(window, event);
            meter::on_window_event(window, event);
        })
        .on_page_load(meter::on_page_load)
        .setup(|app| {
            main_window::fit_to_screen(app);
            let handle = app.handle();
            log::open(handle);
            let settings = commands::read_settings(handle).unwrap_or_default();
            app.manage(video::window::VideoPlace::new(
                settings.video.window.clone(),
            ));
            audio::start(handle, settings);
            app.manage(export::AudioExports::default());
            app.manage(commands::LtcScans::default());
            app.manage(commands::Analyses::default());
            app.manage(commands::MediaWindows::default());
            let args: Vec<_> = std::env::args_os().collect();
            let cwd = std::env::current_dir().unwrap_or_default();
            opened::request(handle, opened::projects_in_args(&args, &cwd));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::project_open,
            opened::project_open_requested,
            commands::project_save,
            commands::project_backup,
            commands::backup_folder,
            commands::media_analyze,
            commands::media_analyze_cancel,
            commands::media_scan_ltc,
            commands::media_scan_ltc_cancel,
            commands::media_window,
            commands::media_window_cancel,
            commands::table_read,
            commands::text_read,
            commands::table_write,
            commands::text_write,
            commands::templates_list,
            commands::template_load,
            commands::template_save,
            commands::settings_load,
            commands::settings_save,
            eos::eos_send,
            audio::audio_devices,
            audio::midi_ports,
            audio::audio_input_devices,
            audio::midi_input_ports,
            audio::network_interfaces,
            audio::osc_set_events,
            audio::osc_send_loop_state,
            audio::osc_send_status,
            audio::engine_status,
            audio::engine_levels,
            audio::transport_load,
            audio::transport_edit,
            audio::transport_play,
            audio::transport_pause,
            audio::transport_seek,
            audio::transport_return_to_start,
            audio::transport_set_next,
            audio::engine_stop_chasing,
            audio::engine_set_tracks,
            audio::engine_set_loop,
            audio::engine_clear_cache,
            audio::engine_set_slot_mix,
            meter::meter_watch,
            export::audio_export,
            export::audio_export_cancel,
            video::video_serve,
            video::video_unserve,
            video::video_clear,
            video::window::video_monitors,
            video::window::video_window_open,
            video::window::video_window_close,
            video::window::video_window_feed,
            video::window::video_window_state,
            video::window::video_window_set_fullscreen,
            menu::menu_set_accelerators,
            menu::menu_set_checked,
            log::open_log_folder,
            log::log_page_error,
        ])
        .build(context)
        .expect("Cuebo could not start");
    app.run(|app, event| {
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { urls } = &event {
            main_window::bring_to_front(app);
            let paths = urls.iter().filter_map(|url| url.to_file_path().ok());
            opened::request(app, opened::projects_in(paths));
        }
        if let tauri::RunEvent::Exit = event {
            if let Some(host) = app.try_state::<audio::AudioHost>() {
                host.shutdown();
            }
        }
    });
}
