use tauri::{App, AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

use crate::menu::MAIN_LABEL;

/// A rectangle in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// The main window's place in `area`, the work area of its screen, and its smallest size.
/// `want` and `min` are inside sizes and `frame` what the title bar and borders add; the
/// result is the window's outer corner with its inside size. The whole window, frame
/// included, stays in the area, even when that is smaller than `min`.
pub fn fit(want: (u32, u32), min: (u32, u32), frame: (u32, u32), area: Rect) -> (Rect, (u32, u32)) {
    let outer_width = want.0.saturating_add(frame.0).min(area.width);
    let outer_height = want.1.saturating_add(frame.1).min(area.height);
    let width = outer_width.saturating_sub(frame.0);
    let height = outer_height.saturating_sub(frame.1);
    let place = Rect {
        x: area.x + (i64::from(area.width) - i64::from(outer_width)) as i32 / 2,
        y: area.y + (i64::from(area.height) - i64::from(outer_height)) as i32 / 2,
        width,
        height,
    };
    (place, (min.0.min(width), min.1.min(height)))
}

/// On a screen too small for the window of tauri.conf.json, say 1920×1080 at 125 %, it would
/// open with its bottom off the screen. The window is built hidden and shown here, placed or
/// not, so that it does not jump.
pub fn fit_to_screen(app: &App) {
    let Some(window) = app.get_webview_window(MAIN_LABEL) else {
        return;
    };
    place(app, &window);
    if let Err(error) = window.show() {
        crate::log::line(format_args!("Cuebo could not show its window: {error}"));
    }
}

fn place(app: &App, window: &WebviewWindow) {
    let Some(config) = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN_LABEL)
    else {
        return;
    };
    let monitor = window.current_monitor().ok().flatten();
    let Some(monitor) = monitor.or_else(|| window.primary_monitor().ok().flatten()) else {
        return;
    };
    let scale = monitor.scale_factor();
    let physical = |logical: f64| (logical * scale).round() as u32;
    let want = (physical(config.width), physical(config.height));
    let min = (
        config.min_width.map_or(0, physical),
        config.min_height.map_or(0, physical),
    );
    let work = monitor.work_area();
    let area = Rect {
        x: work.position.x,
        y: work.position.y,
        width: work.size.width,
        height: work.size.height,
    };
    // set_size is the inside of the window; set_position its outer corner.
    // shortcut: on Linux tao reads the frame as (0, 0) until the window is mapped, so a GTK
    // title bar is left out; measure it through GTK if a short work area cuts it off.
    let frame = match (window.outer_size(), window.inner_size()) {
        (Ok(outer), Ok(inner)) => (
            outer.width.saturating_sub(inner.width),
            outer.height.saturating_sub(inner.height),
        ),
        _ => (0, 0),
    };
    let (place, min) = fit(want, min, frame, area);
    let _ = window.set_min_size(Some(PhysicalSize::new(min.0, min.1)));
    let _ = window.set_size(PhysicalSize::new(place.width, place.height));
    let _ = window.set_position(PhysicalPosition::new(place.x, place.y));
}

pub fn bring_to_front(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN_LABEL) else {
        return;
    };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

#[cfg(test)]
mod tests {
    use super::*;

    const WANT: (u32, u32) = (1440, 900);
    const MIN: (u32, u32) = (1024, 640);

    fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn within(place: Rect, area: Rect) -> bool {
        place.x >= area.x
            && place.y >= area.y
            && i64::from(place.x) + i64::from(place.width)
                <= i64::from(area.x) + i64::from(area.width)
            && i64::from(place.y) + i64::from(place.height)
                <= i64::from(area.y) + i64::from(area.height)
    }

    #[test]
    fn a_work_area_lower_than_the_window_cuts_its_height() {
        let area = rect(0, 0, 1536, 816);
        let (place, min) = fit(WANT, MIN, (0, 0), area);
        assert_eq!(place, rect(48, 0, 1440, 816));
        assert!(within(place, area));
        assert_eq!(min, MIN);
    }

    #[test]
    fn a_large_screen_keeps_the_size_and_centres_it() {
        let area = rect(0, 0, 2560, 1400);
        let (place, min) = fit(WANT, MIN, (0, 0), area);
        assert_eq!(place, rect(560, 250, 1440, 900));
        assert_eq!(min, MIN);
    }

    #[test]
    fn a_work_area_away_from_the_origin_holds_the_window() {
        // A second screen to the left, with the taskbar on its left; one above, with it on top.
        for area in [rect(-1856, 0, 1856, 1040), rect(0, -1040, 1536, 816)] {
            let (place, _) = fit(WANT, MIN, (0, 0), area);
            assert!(within(place, area), "{area:?} {place:?}");
        }
        let (place, _) = fit(WANT, MIN, (0, 0), rect(64, 40, 1472, 776));
        assert_eq!(place, rect(80, 40, 1440, 776));
    }

    #[test]
    fn the_title_bar_and_borders_stay_in_the_work_area_too() {
        let area = rect(0, 0, 1920, 1020);
        let frame = (16, 39);
        let (place, min) = fit((1800, 1125), (1280, 800), frame, area);
        assert_eq!(place, rect(52, 0, 1800, 981));
        let outer = rect(
            place.x,
            place.y,
            place.width + frame.0,
            place.height + frame.1,
        );
        assert!(within(outer, area));
        assert_eq!(min, (1280, 800));
        // On a large screen the frame is centred with the rest.
        let (place, _) = fit(WANT, MIN, frame, rect(0, 0, 2560, 1400));
        assert_eq!(place, rect(552, 230, 1440, 900));
    }

    #[test]
    fn the_main_window_is_built_hidden_so_that_placing_it_does_not_show() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let main = conf["app"]["windows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|w| w["label"].as_str().unwrap_or("main") == MAIN_LABEL)
            .unwrap();
        assert_eq!(main["visible"], false);
    }

    #[test]
    fn a_work_area_smaller_than_the_least_size_is_filled() {
        let area = rect(10, 20, 800, 600);
        let (place, min) = fit(WANT, MIN, (0, 0), area);
        assert_eq!(place, area);
        assert_eq!(min, (800, 600));
    }
}
