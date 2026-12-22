//! The second window: the video of the playing track, for another screen. It may only read
//! what the main window sends it and the engine's transport, never change the project.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, Window, WindowEvent,
};

use super::VideoTable;
use crate::audio::TransportPayload;
use crate::commands::{config_dir, CommandError};
use crate::menu::MAIN_LABEL;
use crate::settings::{self, NotesOverlay, VideoWindow, WindowOverlay};

pub const LABEL: &str = "video";
/// To the video window: what it shows, sent by the main window.
pub const FEED_EVENT: &str = "video://cues";
/// To the video window: `true` or `false`, when it took or left full screen on its own.
pub const FULLSCREEN_EVENT: &str = "video://fullscreen";
/// To every window: `{ open }`, when the video window opens or closes.
pub const WINDOW_EVENT: &str = "video://window";
/// The same page as the main window, so the same Content-Security-Policy.
pub const PAGE: &str = "index.html?view=video";
const MAX_FEED_CUES: usize = 20_000;
const MAX_FEED_CUE_TYPES: usize = 256;
const MAX_FEED_TEXT: usize = 4096;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Monitor {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub primary: bool,
    #[serde(skip)]
    pub scale: f64,
}

/// In physical pixels of the desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

fn inside(place: &Place, screen: &Monitor) -> bool {
    let right = i64::from(place.x) + i64::from(place.width);
    let bottom = i64::from(place.y) + i64::from(place.height);
    place.x >= screen.x
        && place.y >= screen.y
        && right <= i64::from(screen.x) + i64::from(screen.width)
        && bottom <= i64::from(screen.y) + i64::from(screen.height)
}

/// Where the window opens: its saved place when that monitor is still there and the window fits
/// on it; otherwise the middle of that monitor, or of the main one when it is gone. With no main
/// monitor (Wayland names none), the one holding `main_at`, the middle of the main window.
pub fn placement(
    saved: &VideoWindow,
    main_at: Option<(i32, i32)>,
    monitors: &[Monitor],
) -> Option<Place> {
    // A monitor of no size (some drivers report one while it wakes) cannot hold the window.
    let usable = || {
        monitors
            .iter()
            .filter(|monitor| monitor.width > 0 && monitor.height > 0)
    };
    let holds = |(x, y): (i32, i32), monitor: &Monitor| {
        let (x, y) = (i64::from(x), i64::from(y));
        x >= i64::from(monitor.x)
            && y >= i64::from(monitor.y)
            && x < i64::from(monitor.x) + i64::from(monitor.width)
            && y < i64::from(monitor.y) + i64::from(monitor.height)
    };
    let primary = usable()
        .find(|monitor| monitor.primary)
        .or_else(|| main_at.and_then(|at| usable().find(|monitor| holds(at, monitor))))
        .or(usable().next())?;
    let named = saved
        .monitor
        .as_deref()
        .and_then(|name| usable().find(|monitor| monitor.name == name));
    let screen = named.unwrap_or(primary);
    let placed = named.is_some() && saved.x.is_some() && saved.y.is_some();
    // A saved size is in physical pixels; the default is meant at the screen's own scale.
    let scale = if placed { 1.0 } else { screen.scale.max(1.0) };
    let width = ((f64::from(saved.width) * scale) as u32).clamp(1, screen.width.max(1));
    let height = ((f64::from(saved.height) * scale) as u32).clamp(1, screen.height.max(1));
    if let (true, Some(x), Some(y)) = (placed, saved.x, saved.y) {
        let place = Place {
            x,
            y,
            width,
            height,
        };
        if inside(&place, screen) {
            return Some(place);
        }
    }
    Some(Place {
        x: screen.x + ((screen.width - width) / 2) as i32,
        y: screen.y + ((screen.height - height) / 2) as i32,
        width,
        height,
    })
}

fn monitor_of(monitor: &tauri::Monitor) -> Monitor {
    let position = monitor.position();
    let size = monitor.size();
    Monitor {
        name: monitor.name().cloned().unwrap_or_default(),
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
        primary: false,
        scale: monitor.scale_factor(),
    }
}

// Monitors without a name all have the same empty one: those are told apart by where they are.
fn same_monitor(a: &Monitor, b: &Monitor) -> bool {
    if a.name.is_empty() || b.name.is_empty() {
        (a.x, a.y, a.width, a.height) == (b.x, b.y, b.width, b.height)
    } else {
        a.name == b.name
    }
}

fn mark_primary(mut monitors: Vec<Monitor>, main: Option<&Monitor>) -> Vec<Monitor> {
    for monitor in &mut monitors {
        monitor.primary = main.is_some_and(|main| same_monitor(main, monitor));
    }
    monitors
}

fn monitors(app: &AppHandle) -> Vec<Monitor> {
    let main = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|main| monitor_of(&main));
    let all = app.available_monitors().unwrap_or_default();
    mark_primary(all.iter().map(monitor_of).collect(), main.as_ref())
}

/// The window's place as last seen, kept here so a save from the page cannot put back an old one.
#[derive(Default)]
pub struct VideoPlace(pub Mutex<VideoWindow>);

impl VideoPlace {
    pub fn new(saved: VideoWindow) -> Self {
        Self(Mutex::new(saved))
    }

    pub fn lock(&self) -> std::sync::MutexGuard<'_, VideoWindow> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Only what the overlays and the picture need; the video window never sees the project.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VideoFeed {
    pub track_id: Option<String>,
    pub video: Option<FeedVideo>,
    pub track_seconds: f64,
    pub frame_rate: String,
    pub offset_frames: i64,
    pub cues: Vec<FeedCue>,
    pub cue_types: Vec<FeedCueType>,
    pub notes_overlay: NotesOverlay,
    pub window_overlay: WindowOverlay,
    pub language: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FeedVideo {
    pub url: String,
    pub name: String,
    pub offset_seconds: f64,
    /// The file is gone or unverified: the window says so instead of playing.
    pub missing: bool,
    /// The shell would not serve the file.
    pub refused: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FeedCue {
    pub id: String,
    pub frame: i64,
    pub type_id: String,
    pub label: String,
    pub number: Option<String>,
    pub note: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FeedCueType {
    pub id: String,
    pub color: String,
}

fn invalid(message: impl ToString) -> CommandError {
    CommandError::new("invalid", message)
}

fn check_feed(feed: &VideoFeed, table: &VideoTable) -> Result<(), CommandError> {
    if feed.cues.len() > MAX_FEED_CUES || feed.cue_types.len() > MAX_FEED_CUE_TYPES {
        return Err(invalid("too many cues for the video window"));
    }
    let texts = feed
        .cues
        .iter()
        .flat_map(|cue| [&cue.label, &cue.note])
        .chain(feed.video.iter().map(|video| &video.name));
    if texts.into_iter().any(|text| text.len() > MAX_FEED_TEXT) {
        return Err(invalid("a text is too long for the video window"));
    }
    if !feed.track_seconds.is_finite()
        || feed
            .video
            .as_ref()
            .is_some_and(|video| !video.offset_seconds.is_finite())
    {
        return Err(invalid("a time is not a number"));
    }
    // The window plays only what this shell serves; a file it cannot play has no address.
    if let Some(video) = &feed.video {
        let playable = if video.missing || video.refused {
            video.url.is_empty()
        } else {
            table.is_served_url(&video.url)
        };
        if !playable {
            return Err(invalid("the video window plays only served videos"));
        }
    }
    Ok(())
}

fn last<T: Clone>(slot: &Mutex<Option<T>>) -> Option<T> {
    slot.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// The last of each, for a window that opens after they were sent.
#[derive(Default)]
pub struct VideoFeedState {
    feed: Mutex<Option<VideoFeed>>,
    transport: Mutex<Option<TransportPayload>>,
}

impl VideoFeedState {
    /// A feed of a closed window may name videos no longer served.
    pub fn forget_feed(&self) {
        *self
            .feed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }

    pub fn remember_transport(&self, payload: &TransportPayload) {
        *self
            .transport
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(payload.clone());
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoWindowState {
    pub feed: Option<VideoFeed>,
    pub transport: Option<TransportPayload>,
    pub fullscreen: bool,
}

// The full screen `open` asked for and the window has not shown yet: placing it moves it first,
// and the system may take a while to make it full screen.
static AWAITED: Mutex<Option<bool>> = Mutex::new(None);

fn awaited() -> std::sync::MutexGuard<'static, Option<bool>> {
    AWAITED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What a move or resize says of full screen: None while the one awaited has not shown, when
/// nothing is to be recorded; otherwise whether the saved flag changed.
fn note_fullscreen(
    place: &mut VideoWindow,
    awaited: &mut Option<bool>,
    fullscreen: bool,
) -> Option<bool> {
    if let Some(wanted) = *awaited {
        if fullscreen != wanted {
            return None;
        }
        *awaited = None;
    }
    let changed = place.fullscreen != fullscreen;
    place.fullscreen = fullscreen;
    Some(changed)
}

/// Remembers where the window is as it moves; a full screen place is not its own.
fn follow(window: &Window, event: &WindowEvent) {
    if !matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_)) {
        return;
    }
    // The system's own button or shortcut changes full screen without the page.
    let fullscreen = window.is_fullscreen().unwrap_or(false);
    let noted = note_fullscreen(
        &mut window.app_handle().state::<VideoPlace>().lock(),
        &mut awaited(),
        fullscreen,
    );
    let Some(changed) = noted else {
        return;
    };
    if changed {
        let _ = window.emit_to(LABEL, FULLSCREEN_EVENT, fullscreen);
    }
    if fullscreen || window.is_minimized().unwrap_or(false) {
        return;
    }
    let (Ok(position), Ok(size)) = (window.outer_position(), window.inner_size()) else {
        return;
    };
    if size.width == 0 || size.height == 0 {
        return;
    }
    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .and_then(|monitor| monitor.name().cloned());
    let place = window.app_handle().state::<VideoPlace>();
    let mut saved = place.lock();
    saved.monitor = monitor;
    saved.x = Some(position.x);
    saved.y = Some(position.y);
    saved.width = size.width;
    saved.height = size.height;
}

/// Writes the window's place into the settings file, under the lock of every save.
pub fn save_place(app: &AppHandle) {
    let Ok(dir) = config_dir(app) else {
        return;
    };
    let _saving = settings::saving();
    if crate::commands::settings_unread() {
        return;
    }
    let place = app.state::<VideoPlace>();
    let saved = place.lock();
    if let Err(error) = settings::save_video_window(&dir, &saved) {
        crate::log::line(format_args!(
            "Cuebo could not save the video window's place: {error}"
        ));
    }
}

/// For the window events of the app: the video window follows the main one out.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    let app = window.app_handle();
    if window.label() == LABEL {
        follow(window, event);
        if let WindowEvent::Destroyed = event {
            *awaited() = None;
            app.state::<VideoFeedState>().forget_feed();
            save_place(app);
            let _ = app.emit(WINDOW_EVENT, serde_json::json!({ "open": false }));
        }
    } else if let WindowEvent::Destroyed = event {
        if let Some(video) = app.get_webview_window(LABEL) {
            let _ = video.destroy();
        }
    }
}

// Two opens at once would both find no window and both build one.
static OPENING: Mutex<()> = Mutex::new(());

/// The middle of the main window, in physical pixels of the desktop.
fn main_window_at(app: &AppHandle) -> Option<(i32, i32)> {
    let main = app.get_webview_window(MAIN_LABEL)?;
    let (position, size) = (main.outer_position().ok()?, main.outer_size().ok()?);
    let half = |length: u32| i32::try_from(length / 2).unwrap_or(i32::MAX);
    Some((
        position.x.saturating_add(half(size.width)),
        position.y.saturating_add(half(size.height)),
    ))
}

fn open(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let _opening = OPENING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(window) = app.get_webview_window(LABEL) {
        window.unminimize()?;
        window.show()?;
        window.set_focus()?;
        return Ok(window);
    }
    let saved = app.state::<VideoPlace>().lock().clone();
    *awaited() = Some(saved.fullscreen);
    let build = || {
        let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(PAGE.into()))
            .title("Cuebo Video")
            .visible(false)
            .build()?;
        if let Some(place) = placement(&saved, main_window_at(app), &monitors(app)) {
            window.set_size(PhysicalSize::new(place.width, place.height))?;
            window.set_position(PhysicalPosition::new(place.x, place.y))?;
        }
        window.set_fullscreen(saved.fullscreen)?;
        tauri::Result::Ok(window)
    };
    let window = build().inspect_err(|_| *awaited() = None)?;
    window.show()?;
    window.set_focus()?;
    let _ = app.emit(WINDOW_EVENT, serde_json::json!({ "open": true }));
    Ok(window)
}

fn io(error: tauri::Error) -> CommandError {
    CommandError::new("io", error)
}

#[tauri::command]
pub fn video_monitors(app: AppHandle) -> Vec<Monitor> {
    monitors(&app)
}

// Async: a window built on the main thread's command handler deadlocks on Windows.
#[tauri::command(async)]
pub fn video_window_open(app: AppHandle) -> Result<(), CommandError> {
    open(&app).map(|_| ()).map_err(io)
}

#[tauri::command]
pub fn video_window_close(app: AppHandle) -> Result<(), CommandError> {
    match app.get_webview_window(LABEL) {
        Some(window) => window.destroy().map_err(io),
        None => Ok(()),
    }
}

/// From the main window: what the video window shows. Kept for a window that opens later.
#[tauri::command]
pub fn video_window_feed(
    app: AppHandle,
    table: State<'_, VideoTable>,
    state: State<'_, VideoFeedState>,
    feed: VideoFeed,
) -> Result<(), CommandError> {
    check_feed(&feed, &table)?;
    *state
        .feed
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(feed.clone());
    if app.get_webview_window(LABEL).is_some() {
        let _ = app.emit_to(LABEL, FEED_EVENT, feed);
    }
    Ok(())
}

/// For the video window as it starts: the last feed and the engine's last transport state.
#[tauri::command]
pub fn video_window_state(
    state: State<'_, VideoFeedState>,
    place: State<'_, VideoPlace>,
) -> VideoWindowState {
    VideoWindowState {
        feed: last(&state.feed),
        transport: last(&state.transport),
        fullscreen: place.lock().fullscreen,
    }
}

/// Only the video window itself, so its page cannot change another window.
#[tauri::command]
pub fn video_window_set_fullscreen(window: Window, fullscreen: bool) -> Result<bool, CommandError> {
    if window.label() != LABEL {
        return Err(invalid("only the video window"));
    }
    window.set_fullscreen(fullscreen).map_err(io)?;
    *awaited() = None;
    window.app_handle().state::<VideoPlace>().lock().fullscreen = fullscreen;
    Ok(fullscreen)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(name: &str, x: i32, width: u32, primary: bool) -> Monitor {
        Monitor {
            name: name.into(),
            x,
            y: 0,
            width,
            height: 1080,
            primary,
            scale: 1.0,
        }
    }

    fn saved(monitor: Option<&str>, x: i32, y: i32, width: u32, height: u32) -> VideoWindow {
        VideoWindow {
            monitor: monitor.map(Into::into),
            x: Some(x),
            y: Some(y),
            width,
            height,
            fullscreen: false,
        }
    }

    fn desk() -> Vec<Monitor> {
        vec![
            monitor("DP-2", 1920, 1920, false),
            monitor("eDP-1", 0, 1920, true),
        ]
    }

    #[test]
    fn a_monitor_of_no_size_is_never_used() {
        let asleep = |name: &str, width, height, primary| Monitor {
            height,
            ..monitor(name, 0, width, primary)
        };
        let gone = saved(Some("gone"), 0, 0, 960, 540);
        assert_eq!(
            placement(&gone, None, &[asleep("eDP-1", 0, 1080, true)]),
            None
        );
        assert_eq!(
            placement(&gone, None, &[asleep("eDP-1", 1920, 0, true)]),
            None
        );
        let screens = [
            asleep("eDP-1", 0, 0, true),
            monitor("DP-2", 1920, 1920, false),
        ];
        let there = saved(Some("eDP-1"), 0, 0, 960, 540);
        assert_eq!(
            placement(&there, None, &screens),
            Some(Place {
                x: 1920 + 480,
                y: 270,
                width: 960,
                height: 540
            })
        );
    }

    #[test]
    fn only_the_real_main_monitor_is_primary() {
        let unnamed = |x| monitor("", x, 1920, false);
        let marked = mark_primary(vec![unnamed(0), unnamed(1920)], Some(&unnamed(1920)));
        assert_eq!(
            marked.iter().map(|m| m.primary).collect::<Vec<_>>(),
            [false, true]
        );
        let named = mark_primary(desk(), Some(&monitor("eDP-1", 0, 1920, false)));
        assert_eq!(
            named.iter().map(|m| m.primary).collect::<Vec<_>>(),
            [false, true]
        );
        assert!(mark_primary(desk(), None).iter().all(|m| !m.primary));
    }

    #[test]
    fn a_saved_monitor_that_is_gone_opens_on_the_primary() {
        let gone = saved(Some("HDMI-1"), 4000, 200, 1280, 720);
        assert_eq!(
            placement(&gone, None, &desk()),
            Some(Place {
                x: 320,
                y: 180,
                width: 1280,
                height: 720
            })
        );
        // Larger than the main screen: it is made to fit.
        let big = saved(Some("HDMI-1"), 4000, 0, 2560, 1440);
        assert_eq!(
            placement(&big, None, &desk()),
            Some(Place {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080
            })
        );
        // No monitor is marked primary: the first one.
        let unmarked = vec![
            monitor("A", -1920, 1920, false),
            monitor("B", 0, 1920, false),
        ];
        assert_eq!(placement(&gone, None, &unmarked).unwrap().x, -1920 + 320);
        assert_eq!(placement(&gone, None, &[]), None);
    }

    #[test]
    fn a_saved_place_opens_where_it_was() {
        let there = saved(Some("DP-2"), 2000, 100, 1280, 720);
        assert_eq!(
            placement(&there, None, &desk()),
            Some(Place {
                x: 2000,
                y: 100,
                width: 1280,
                height: 720
            })
        );
    }

    #[test]
    fn a_place_off_its_monitor_opens_in_its_middle() {
        // On DP-2 but hanging off its right edge: the middle of DP-2, never off the screen.
        let off = saved(Some("DP-2"), 3500, 900, 1280, 720);
        assert_eq!(
            placement(&off, None, &desk()),
            Some(Place {
                x: 1920 + 320,
                y: 180,
                width: 1280,
                height: 720
            })
        );
        let above = saved(Some("DP-2"), 2000, -50, 1280, 720);
        assert_eq!(placement(&above, None, &desk()).unwrap().y, 180);
    }

    #[test]
    fn the_first_time_it_opens_on_the_primary_at_its_scale() {
        let mut screens = desk();
        screens[1].scale = 2.0;
        screens[1].width = 3840;
        screens[1].height = 2160;
        let first = VideoWindow::default();
        let place = placement(&first, None, &screens).unwrap();
        assert_eq!((place.width, place.height), (1920, 1080));
        assert_eq!((place.x, place.y), (960, 540));
    }

    fn feed(url: &str) -> VideoFeed {
        VideoFeed {
            track_id: Some("t".into()),
            video: Some(FeedVideo {
                url: url.into(),
                name: "a.mp4".into(),
                offset_seconds: 0.0,
                missing: false,
                refused: false,
            }),
            track_seconds: 60.0,
            frame_rate: "25".into(),
            offset_frames: 0,
            cues: Vec::new(),
            cue_types: Vec::new(),
            notes_overlay: NotesOverlay::default(),
            window_overlay: WindowOverlay::default(),
            language: "en".into(),
        }
    }

    #[test]
    fn the_feed_plays_only_served_videos() {
        let show = super::super::tests::Show::new();
        let path = show.file("a.mp4", b"video");
        let url = show.table.serve("t", "aux1", &path).unwrap();
        assert!(check_feed(&feed(&url), &show.table).is_ok());
        let token = super::super::tests::TOKEN;
        for wrong in [
            "https://example.com/a.mp4".to_string(),
            "file:///home/a.mp4".to_string(),
            url.replace(token, &"0".repeat(32)),
            "http://127.0.0.1:8123/".to_string(),
            format!("http://127.0.0.1:8124/{token}/t/aux1"),
            format!("http://127.0.0.1:8123/{token}@evil/t/aux1"),
        ] {
            let error = check_feed(&feed(&wrong), &show.table).unwrap_err();
            assert_eq!(error.code, "invalid", "{wrong}");
        }
        let mut none = feed(&url);
        none.video = None;
        assert!(check_feed(&none, &show.table).is_ok());
        let mut missing = feed("");
        missing.video.as_mut().unwrap().missing = true;
        assert!(check_feed(&missing, &show.table).is_ok());
        missing.video.as_mut().unwrap().url = url.clone();
        assert!(check_feed(&missing, &show.table).is_err());
        let mut refused = feed("");
        refused.video.as_mut().unwrap().refused = true;
        assert!(check_feed(&refused, &show.table).is_ok());
        refused.video.as_mut().unwrap().url = url;
        assert!(check_feed(&refused, &show.table).is_err());
    }

    #[test]
    fn a_full_screen_the_system_changed_is_followed() {
        let mut place = saved(None, 0, 0, 1280, 720);
        let mut none = None;
        assert_eq!(note_fullscreen(&mut place, &mut none, false), Some(false));
        assert_eq!(note_fullscreen(&mut place, &mut none, true), Some(true));
        assert!(place.fullscreen);
        assert_eq!(note_fullscreen(&mut place, &mut none, true), Some(false));
        assert_eq!(note_fullscreen(&mut place, &mut none, false), Some(true));
        assert!(!place.fullscreen);
    }

    #[test]
    fn opening_in_full_screen_keeps_the_saved_flag_while_it_is_placed() {
        let mut place = saved(None, 0, 0, 1280, 720);
        place.fullscreen = true;
        let mut awaited = Some(true);
        // Sized and moved before full screen shows: those say nothing of it.
        assert_eq!(note_fullscreen(&mut place, &mut awaited, false), None);
        assert_eq!(note_fullscreen(&mut place, &mut awaited, false), None);
        assert!(place.fullscreen);
        assert_eq!(note_fullscreen(&mut place, &mut awaited, true), Some(false));
        assert_eq!(awaited, None);
        // From then on the system's own changes are followed again.
        assert_eq!(note_fullscreen(&mut place, &mut awaited, false), Some(true));
        assert!(!place.fullscreen);
    }

    #[test]
    fn with_no_main_monitor_it_opens_where_the_main_window_is() {
        let gone = saved(None, 0, 0, 1280, 720);
        let unmarked = vec![
            monitor("A", -1920, 1920, false),
            monitor("B", 0, 1920, false),
        ];
        // The main window's middle is on B.
        assert_eq!(
            placement(&gone, Some((900, 500)), &unmarked).unwrap().x,
            320
        );
        // Off every screen, or not known: the first one.
        assert_eq!(
            placement(&gone, Some((9000, 500)), &unmarked).unwrap().x,
            -1920 + 320
        );
        assert_eq!(placement(&gone, None, &unmarked).unwrap().x, -1920 + 320);
        // A main monitor still wins.
        let marked = vec![
            monitor("A", -1920, 1920, true),
            monitor("B", 0, 1920, false),
        ];
        assert_eq!(
            placement(&gone, Some((900, 500)), &marked).unwrap().x,
            -1920 + 320
        );
    }

    #[test]
    fn a_closed_window_does_not_show_its_old_feed_again() {
        let state = VideoFeedState::default();
        *state.feed.lock().unwrap() = Some(feed(""));
        state.forget_feed();
        assert!(last(&state.feed).is_none());
    }

    #[test]
    fn a_feed_with_project_fields_is_refused() {
        // Only the overlay's fields: a cue's OSC text or a track's path never reach the window.
        let cue = r#"{ "id": "c", "frame": 1, "typeId": "x", "label": "", "number": null,
                       "note": "", "osc": "/go" }"#;
        assert!(serde_json::from_str::<FeedCue>(cue).is_err());
        let video = r#"{ "url": "u", "name": "a", "offsetSeconds": 0, "missing": false,
                         "refused": false, "absolutePath": "/home/a.mp4" }"#;
        assert!(serde_json::from_str::<FeedVideo>(video).is_err());
    }

    #[test]
    fn a_feed_out_of_bounds_is_refused() {
        let show = super::super::tests::Show::new();
        let mut many = feed("");
        many.video = None;
        let cue = FeedCue {
            id: "c".into(),
            frame: 0,
            type_id: "x".into(),
            label: String::new(),
            number: None,
            note: String::new(),
        };
        many.cues = vec![cue.clone(); MAX_FEED_CUES + 1];
        assert!(check_feed(&many, &show.table).is_err());
        many.cues = vec![
            FeedCue {
                note: "n".repeat(MAX_FEED_TEXT + 1),
                ..cue
            };
            1
        ];
        assert!(check_feed(&many, &show.table).is_err());
        many.cues.clear();
        many.track_seconds = f64::NAN;
        assert!(check_feed(&many, &show.table).is_err());
    }

    fn capability(text: &str) -> (Vec<String>, Vec<String>) {
        let value: serde_json::Value = serde_json::from_str(text).unwrap();
        let strings = |key: &str| -> Vec<String> {
            value[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|one| one.as_str().unwrap().to_string())
                .collect()
        };
        (strings("windows"), strings("permissions"))
    }

    const MAIN: &str = include_str!("../../capabilities/default.json");
    const VIDEO: &str = include_str!("../../capabilities/video.json");

    #[test]
    fn the_video_window_has_no_project_commands() {
        let (windows, mut permissions) = capability(VIDEO);
        assert_eq!(windows, [LABEL]);
        permissions.sort();
        assert_eq!(
            permissions,
            [
                "allow-video-window-set-fullscreen",
                "allow-video-window-state",
                "core:event:allow-listen",
                "core:event:allow-unlisten",
            ]
        );
        let (windows, main) = capability(MAIN);
        assert_eq!(windows, ["main"]);
        for command in [
            "project-save",
            "settings-save",
            "transport-play",
            "video-serve",
            "meter-watch",
            "menu-set-accelerators",
            "menu-set-checked",
            "osc-send-status",
        ] {
            let permission = format!("allow-{command}");
            assert!(main.contains(&permission), "{command}");
            assert!(!permissions.contains(&permission), "{command}");
        }
    }

    /// The commands of `generate_handler!`, of the build manifest, and of the two capabilities.
    #[test]
    fn every_command_is_declared_and_given_to_one_window() {
        let lib = include_str!("../lib.rs");
        let handler = lib.split("generate_handler![").nth(1).unwrap();
        let mut handled: Vec<String> = handler[..handler.find(']').unwrap()]
            .split(',')
            .filter_map(|path| path.trim().rsplit("::").next())
            .filter(|name| !name.is_empty())
            .map(String::from)
            .collect();
        let build = include_str!("../../build.rs");
        let list = build.split("COMMANDS: &[&str] = &[").nth(1).unwrap();
        let mut declared: Vec<String> = list[..list.find("];").unwrap()]
            .split(',')
            .map(|name| name.trim().trim_matches('"').to_string())
            .filter(|name| !name.is_empty())
            .collect();
        handled.sort();
        declared.sort();
        assert_eq!(handled, declared);
        let (_, main) = capability(MAIN);
        let (_, video) = capability(VIDEO);
        let mut to_main = 0;
        for command in &declared {
            let permission = format!("allow-{}", command.replace('_', "-"));
            let given = [&main, &video]
                .iter()
                .filter(|permissions| permissions.contains(&permission))
                .count();
            assert_eq!(given, 1, "{command}");
            to_main += usize::from(main.contains(&permission));
        }
        // A count, so a command added or dropped by a merge is seen.
        assert_eq!((declared.len(), to_main), (57, 55));
    }

    #[test]
    fn the_video_window_loads_the_same_page() {
        // The policy, with the video server's port, is set on that page for every window.
        assert!(PAGE.starts_with("index.html?"));
    }
}
