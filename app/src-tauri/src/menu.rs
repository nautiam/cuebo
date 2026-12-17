use serde::Deserialize;
use tauri::menu::{
    AboutMetadata, CheckMenuItem, Menu, MenuEvent, MenuItem, MenuItemKind, PredefinedMenuItem,
    Submenu, WINDOW_SUBMENU_ID,
};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::commands::CommandError;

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
    "openLogFolder",
    "toggleVideoWindow",
];
/// Of those, the items with a tick, which shows what the page last reported.
const CHECK_ITEMS: &[&str] = &["toggleNoteOverlay", "toggleLineUp"];
pub const MENU_EVENT: &str = "menu://item";
pub const MAIN_LABEL: &str = "main";
/// The line of NOTICE that GPL-3 asks an interactive program to show.
const COPYRIGHT: &str = "Copyright (C) 2026 Hoang Anh Tuan";

// macOS's own Quit item ends the process without a close request to the window, so the
// unsaved-changes prompt would never run. This menu is the system default with a Quit item
// that asks the windows to close instead.
pub fn macos_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let package = app.package_info();
    let about = AboutMetadata {
        name: Some(package.name.clone()),
        version: Some(package.version.to_string()),
        copyright: Some(COPYRIGHT.into()),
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
            // Line-Up's key comes from the page (`menu_set_accelerators`), the ticks too.
            &Submenu::with_items(
                app,
                "Tools",
                true,
                &[
                    &CheckMenuItem::with_id(
                        app,
                        "toggleNoteOverlay",
                        "Enable Note Overlay",
                        true,
                        false,
                        None::<&str>,
                    )?,
                    &CheckMenuItem::with_id(
                        app,
                        "toggleLineUp",
                        "Media Line-Up",
                        true,
                        false,
                        None::<&str>,
                    )?,
                    &PredefinedMenuItem::separator(app)?,
                    &MenuItem::with_id(
                        app,
                        "openLogFolder",
                        "Open Log Folder",
                        true,
                        None::<&str>,
                    )?,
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

/// The key an item shows, and takes from the window; none clears it.
#[derive(Debug, Deserialize)]
pub struct ItemKey {
    id: String,
    accelerator: Option<String>,
}

const NAMED_KEYS: &[&str] = &[
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Home",
    "End",
    "PageUp",
    "PageDown",
];

// Only what the page's keymap can turn into a physical key; Tauri would drop anything else
// without a word and leave the item with no key.
fn valid_accelerator(text: &str) -> bool {
    let mut key = text;
    for modifier in ["CmdOrCtrl+", "Alt+", "Shift+"] {
        key = key.strip_prefix(modifier).unwrap_or(key);
    }
    let function = key
        .strip_prefix('F')
        .filter(|number| !number.starts_with('0') && number.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=12).contains(&number));
    let single = key.len() == 1
        && key
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    // The system's own items: quit, hide, hide others, minimize, close.
    let system = [
        "CmdOrCtrl+Q",
        "CmdOrCtrl+H",
        "CmdOrCtrl+Alt+H",
        "CmdOrCtrl+M",
        "CmdOrCtrl+W",
    ]
    .contains(&text);
    (single || function || NAMED_KEYS.contains(&key)) && !system
}

fn check_keys(items: &[ItemKey]) -> Result<(), CommandError> {
    let invalid = |message: String| Err(CommandError::new("invalid", message));
    for (index, item) in items.iter().enumerate() {
        if !PAGE_ITEMS.contains(&item.id.as_str()) {
            return invalid(format!("no menu item {:?}", item.id));
        }
        if items[..index].iter().any(|before| before.id == item.id) {
            return invalid(format!("menu item {:?} given twice", item.id));
        }
        if let Some(accelerator) = &item.accelerator {
            if !valid_accelerator(accelerator) {
                return invalid(format!("no key {accelerator:?}"));
            }
        }
    }
    Ok(())
}

fn find_item<R: Runtime>(menu: &Menu<R>, id: &str) -> Option<MenuItemKind<R>> {
    menu.items().ok()?.into_iter().find_map(|kind| match kind {
        MenuItemKind::Submenu(submenu) => submenu.get(id),
        _ => None,
    })
}

/// Sets the keys the page's items show; one item or key it does not know refuses them all.
#[tauri::command]
pub fn menu_set_accelerators(app: AppHandle, items: Vec<ItemKey>) -> Result<(), CommandError> {
    check_keys(&items)?;
    // Windows and Linux have no menu.
    if !cfg!(target_os = "macos") {
        return Ok(());
    }
    let Some(menu) = app.menu() else {
        return Ok(());
    };
    for item in &items {
        let set = match find_item(&menu, &item.id) {
            Some(MenuItemKind::MenuItem(found)) => {
                found.set_accelerator(item.accelerator.as_deref())
            }
            Some(MenuItemKind::Check(found)) => found.set_accelerator(item.accelerator.as_deref()),
            _ => Ok(()),
        };
        set.map_err(|error| CommandError::new("io", error))?;
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct ItemCheck {
    id: String,
    checked: bool,
}

fn check_marks(items: &[ItemCheck]) -> Result<(), CommandError> {
    let invalid = |message: String| Err(CommandError::new("invalid", message));
    for (index, item) in items.iter().enumerate() {
        if !CHECK_ITEMS.contains(&item.id.as_str()) {
            return invalid(format!("no ticked menu item {:?}", item.id));
        }
        if items[..index].iter().any(|before| before.id == item.id) {
            return invalid(format!("menu item {:?} given twice", item.id));
        }
    }
    Ok(())
}

fn check_item<R: Runtime>(app: &AppHandle<R>, id: &str) -> Option<CheckMenuItem<R>> {
    match find_item(&app.menu()?, id)? {
        MenuItemKind::Check(item) => Some(item),
        _ => None,
    }
}

/// One item it does not know refuses them all, as for the keys.
#[tauri::command]
pub fn menu_set_checked(app: AppHandle, items: Vec<ItemCheck>) -> Result<(), CommandError> {
    check_marks(&items)?;
    if !cfg!(target_os = "macos") {
        return Ok(());
    }
    for item in &items {
        if let Some(found) = check_item(&app, &item.id) {
            found
                .set_checked(item.checked)
                .map_err(|error| CommandError::new("io", error))?;
        }
    }
    Ok(())
}

pub fn on_menu_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    let id: &str = event.id().as_ref();
    if PAGE_ITEMS.contains(&id) {
        // The system flips a tick on the click: put it back, as the page may refuse (a dialog
        // open), and its report sets the tick when it does not.
        if CHECK_ITEMS.contains(&id) {
            if let Some(item) = check_item(app, id) {
                let _ = item
                    .is_checked()
                    .and_then(|checked| item.set_checked(!checked));
            }
        }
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
    fn the_about_item_has_the_copyright_of_notice() {
        let notice = include_str!("../../../NOTICE");
        assert_eq!(notice.lines().nth(1), Some(COPYRIGHT));
    }

    #[test]
    fn page_items_are_distinct_and_never_quit() {
        let mut ids = PAGE_ITEMS.to_vec();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), PAGE_ITEMS.len());
        assert!(!PAGE_ITEMS.contains(&QUIT_ID));
    }

    fn key(id: &str, accelerator: Option<&str>) -> ItemKey {
        ItemKey {
            id: id.into(),
            accelerator: accelerator.map(String::from),
        }
    }

    #[test]
    fn keys_the_keymap_can_give_are_taken() {
        for accelerator in [
            "CmdOrCtrl+L",
            "CmdOrCtrl+Shift+I",
            "CmdOrCtrl+Alt+P",
            "V",
            "Shift+V",
            "7",
            "F1",
            "F12",
            "ArrowLeft",
            "PageDown",
        ] {
            assert!(valid_accelerator(accelerator), "{accelerator}");
        }
        let items = [
            key("toggleLineUp", Some("CmdOrCtrl+K")),
            key("toggleVideoWindow", None),
            key("importCues", Some("CmdOrCtrl+Shift+I")),
        ];
        assert_eq!(check_keys(&items), Ok(()));
        assert_eq!(check_keys(&[]), Ok(()));
    }

    #[test]
    fn an_unknown_item_or_key_is_refused() {
        for accelerator in [
            "",
            "l",
            "Cmd+L",
            "Ctrl+L",
            "CmdOrCtrl+",
            "Shift+CmdOrCtrl+L",
            "CmdOrCtrl+CmdOrCtrl+L",
            "CmdOrCtrl+LL",
            ",",
            "<",
            "F0",
            "F01",
            "F13",
            "Space",
            "Escape",
            "CmdOrCtrl+Q ",
            "CmdOrCtrl+Q",
            "CmdOrCtrl+W",
            "CmdOrCtrl+Alt+H",
            "F+5",
            "Ä",
        ] {
            assert!(!valid_accelerator(accelerator), "{accelerator:?}");
        }
        let refused = |items: &[ItemKey]| check_keys(items).unwrap_err().code;
        assert_eq!(refused(&[key("quit", None)]), "invalid");
        assert_eq!(refused(&[key("undo", Some("CmdOrCtrl+Z"))]), "invalid");
        assert_eq!(refused(&[key("toggleLineUp", Some("Meta+L"))]), "invalid");
        let twice = [
            key("toggleLineUp", None),
            key("toggleLineUp", Some("CmdOrCtrl+L")),
        ];
        assert_eq!(refused(&twice), "invalid");
    }

    fn mark(id: &str, checked: bool) -> ItemCheck {
        ItemCheck {
            id: id.to_string(),
            checked,
        }
    }

    #[test]
    fn only_the_ticked_items_take_a_tick() {
        assert!(CHECK_ITEMS.iter().all(|id| PAGE_ITEMS.contains(id)));
        assert!(
            check_marks(&[mark("toggleNoteOverlay", true), mark("toggleLineUp", false)]).is_ok()
        );
        assert!(check_marks(&[]).is_ok());
        let refused = |items: &[ItemCheck]| check_marks(items).unwrap_err().code;
        assert_eq!(refused(&[mark("toggleVideoWindow", true)]), "invalid");
        assert_eq!(refused(&[mark("quit", false)]), "invalid");
        let twice = [mark("toggleLineUp", true), mark("toggleLineUp", false)];
        assert_eq!(refused(&twice), "invalid");
    }
}
