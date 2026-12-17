use tauri::menu::{
    AboutMetadata, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu, WINDOW_SUBMENU_ID,
};
use tauri::{AppHandle, Emitter, Manager, Runtime};

const QUIT_ID: &str = "quit";
/// Items the page carries out: their id goes to it as the payload of `MENU_EVENT`.
const PAGE_ITEMS: &[&str] = &[
    "importCues",
    "exportCues",
    "saveTemplate",
    "loadTemplate",
    "editAllTracks",
    "togglePerTrackVisibility",
    "resetToUsedTypes",
    "copyTypeVisibilityToAllTracks",
    "toggleNoteOverlay",
    "toggleLineUp",
    "toggleVideoWindow",
];
pub const MENU_EVENT: &str = "menu://item";
pub const MAIN_LABEL: &str = "main";

// macOS's own Quit item ends the process without a close request to the window, so the
// unsaved-changes prompt would never run. This menu is the system default with a Quit item
// that asks the windows to close instead.
pub fn macos_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let package = app.package_info();
    let about = AboutMetadata {
        name: Some(package.name.clone()),
        version: Some(package.version.to_string()),
        ..Default::default()
    };
    Menu::with_items(
        app,
        &[
            &Submenu::with_items(
                app,
                package.name.clone(),
                true,
                &[
                    &PredefinedMenuItem::about(app, None, Some(about))?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::services(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::hide(app, None)?,
                    &PredefinedMenuItem::hide_others(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &MenuItem::with_id(
                        app,
                        QUIT_ID,
                        format!("Quit {}", package.name),
                        true,
                        Some("CmdOrCtrl+Q"),
                    )?,
                ],
            )?,
            // The page's own fixed keys: whichever of the two gets the key, the same command runs.
            &Submenu::with_items(
                app,
                "File",
                true,
                &[
                    &MenuItem::with_id(
                        app,
                        "importCues",
                        "Import Cues…",
                        true,
                        Some("CmdOrCtrl+Shift+I"),
                    )?,
                    &MenuItem::with_id(
                        app,
                        "exportCues",
                        "Export Cues…",
                        true,
                        Some("CmdOrCtrl+Shift+E"),
                    )?,
                    &PredefinedMenuItem::separator(app)?,
                    &MenuItem::with_id(app, "saveTemplate", "Save Template…", true, None::<&str>)?,
                    &MenuItem::with_id(app, "loadTemplate", "Load Template…", true, None::<&str>)?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "Edit",
                true,
                &[
                    &PredefinedMenuItem::undo(app, None)?,
                    &PredefinedMenuItem::redo(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::cut(app, None)?,
                    &PredefinedMenuItem::copy(app, None)?,
                    &PredefinedMenuItem::paste(app, None)?,
                    &PredefinedMenuItem::select_all(app, None)?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "View",
                true,
                &[&PredefinedMenuItem::fullscreen(app, None)?],
            )?,
            // No keys, as in CuePoints. In Show Mode, or with no track, the page does nothing.
            &Submenu::with_items(
                app,
                "Track",
                true,
                &[
                    &MenuItem::with_id(
                        app,
                        "editAllTracks",
                        "Edit All Tracks…",
                        true,
                        None::<&str>,
                    )?,
                    &PredefinedMenuItem::separator(app)?,
                    // A plain item: a tick would have to follow undo and every file opened.
                    &MenuItem::with_id(
                        app,
                        "togglePerTrackVisibility",
                        "Cue Type Visibility Per Track",
                        true,
                        None::<&str>,
                    )?,
                    &MenuItem::with_id(
                        app,
                        "resetToUsedTypes",
                        "Reset Type Visibility to Used Types",
                        true,
                        None::<&str>,
                    )?,
                    &MenuItem::with_id(
                        app,
                        "copyTypeVisibilityToAllTracks",
                        "Copy Type Visibility to All Tracks",
                        true,
                        None::<&str>,
                    )?,
                ],
            )?,
            // No ticks, as in Track. Line-Up's key can be changed in Settings, which this menu
            // would not follow, so it shows none.
            &Submenu::with_items(
                app,
                "Tools",
                true,
                &[
                    &MenuItem::with_id(
                        app,
                        "toggleNoteOverlay",
                        "Enable Note Overlay",
                        true,
                        None::<&str>,
                    )?,
                    &MenuItem::with_id(app, "toggleLineUp", "Media Line-Up", true, None::<&str>)?,
                ],
            )?,
            &Submenu::with_id_and_items(
                app,
                WINDOW_SUBMENU_ID,
                "Window",
                true,
                &[
                    &PredefinedMenuItem::minimize(app, None)?,
                    &PredefinedMenuItem::maximize(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::close_window(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &MenuItem::with_id(
                        app,
                        "toggleVideoWindow",
                        "Video Window",
                        true,
                        None::<&str>,
                    )?,
                ],
            )?,
        ],
    )
}

pub fn on_menu_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    let id: &str = event.id().as_ref();
    if PAGE_ITEMS.contains(&id) {
        let _ = app.emit_to(MAIN_LABEL, MENU_EVENT, id);
        return;
    }
    if id != QUIT_ID {
        return;
    }
    // `close` raises the close request the page answers; `destroy` would skip it. The video
    // window closes when the main one is gone, so a quit the page cancels leaves it open.
    if let Some(main) = app.get_webview_window(MAIN_LABEL) {
        let _ = main.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_items_are_distinct_and_never_quit() {
        let mut ids = PAGE_ITEMS.to_vec();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), PAGE_ITEMS.len());
        assert!(!PAGE_ITEMS.contains(&QUIT_ID));
    }
}
