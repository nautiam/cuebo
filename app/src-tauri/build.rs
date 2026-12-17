// Declared, a command is refused to any window whose capability does not list it, so the video
// window cannot reach the project. A command left out here is refused to every window.
const COMMANDS: &[&str] = &[
    "project_open",
    "project_save",
    "project_backup",
    "backup_folder",
    "media_analyze",
    "media_scan_ltc",
    "media_scan_ltc_cancel",
    "table_read",
    "table_write",
    "templates_list",
    "template_load",
    "template_save",
    "settings_load",
    "settings_save",
    "audio_devices",
    "midi_ports",
    "audio_input_devices",
    "midi_input_ports",
    "network_interfaces",
    "osc_set_events",
    "osc_send_loop_state",
    "osc_send_status",
    "engine_status",
    "engine_levels",
    "transport_load",
    "transport_play",
    "transport_pause",
    "transport_seek",
    "transport_return_to_start",
    "transport_set_next",
    "engine_stop_chasing",
    "engine_set_tracks",
    "engine_set_loop",
    "meter_watch",
    "audio_export",
    "audio_export_cancel",
    "video_serve",
    "video_unserve",
    "video_clear",
    "video_monitors",
    "video_window_open",
    "video_window_close",
    "video_window_feed",
    "video_window_state",
    "video_window_set_fullscreen",
    "menu_set_accelerators",
    "menu_set_checked",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("the Tauri build step failed");
}
