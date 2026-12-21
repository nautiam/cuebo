use tauri::{App, Manager, PhysicalPosition, PhysicalSize};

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
/// The window never reaches past the area, even when that is smaller than `min`.
pub fn fit(want: (u32, u32), min: (u32, u32), area: Rect) -> (Rect, (u32, u32)) {
    let width = want.0.min(area.width);
    let height = want.1.min(area.height);
    let place = Rect {
        x: area.x + (i64::from(area.width) - i64::from(width)) as i32 / 2,
        y: area.y + (i64::from(area.height) - i64::from(height)) as i32 / 2,
        width,
        height,
    };
    (place, (min.0.min(width), min.1.min(height)))
}

/// On a screen too small for the window of tauri.conf.json, say 1920×1080 at 125 %, it would
/// open with its bottom off the screen.
pub fn fit_to_screen(app: &App) {
    let Some(window) = app.get_webview_window(MAIN_LABEL) else {
        return;
    };
    let Some(config) = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN_LABEL)
    else {
        return;
    };
    let Ok(Some(monitor)) = window.current_monitor() else {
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
    let (place, min) = fit(want, min, area);
    let _ = window.set_min_size(Some(PhysicalSize::new(min.0, min.1)));
    let _ = window.set_size(PhysicalSize::new(place.width, place.height));
    let _ = window.set_position(PhysicalPosition::new(place.x, place.y));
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
        let (place, min) = fit(WANT, MIN, area);
        assert_eq!(place, rect(48, 0, 1440, 816));
        assert!(within(place, area));
        assert_eq!(min, MIN);
    }

    #[test]
    fn a_large_screen_keeps_the_size_and_centres_it() {
        let area = rect(0, 0, 2560, 1400);
        let (place, min) = fit(WANT, MIN, area);
        assert_eq!(place, rect(560, 250, 1440, 900));
        assert_eq!(min, MIN);
    }

    #[test]
    fn a_work_area_away_from_the_origin_holds_the_window() {
        // A second screen to the left, with the taskbar on its left; one above, with it on top.
        for area in [rect(-1856, 0, 1856, 1040), rect(0, -1040, 1536, 816)] {
            let (place, _) = fit(WANT, MIN, area);
            assert!(within(place, area), "{area:?} {place:?}");
        }
        let (place, _) = fit(WANT, MIN, rect(64, 40, 1472, 776));
        assert_eq!(place, rect(80, 40, 1440, 776));
    }

    #[test]
    fn a_work_area_smaller_than_the_least_size_is_filled() {
        let area = rect(10, 20, 800, 600);
        let (place, min) = fit(WANT, MIN, area);
        assert_eq!(place, area);
        assert_eq!(min, (800, 600));
    }
}
