//! What the output callback does: music plus LTC, mapped onto the device's channels,
//! with counters the main thread reads afterwards. No audio library in here.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use timecode::ltc::render_ltc;
use timecode::FrameRate;

use crate::channel_map::{mix_interleaved, ChannelSource};
use crate::signal::Music;

/// A device callback is rendered in blocks of at most this many frames, whatever size it asks for,
/// so the scratch buffers can be allocated once, up front.
pub const MAX_BLOCK_FRAMES: usize = 8_192;
/// At most this many backend error messages are kept for the report.
pub const MAX_STREAM_ERRORS: usize = 100;

/// Everything the audio threads tell the main thread.
/// The output callback touches only the atomics, so it never blocks.
pub struct Shared {
    /// Frames of real signal played; the silence after the requested duration is not counted.
    pub frames_rendered: AtomicU64,
    pub callbacks: AtomicU64,
    pub finished: AtomicBool,
    pub underruns: AtomicU64,
    buffer_frames_min: AtomicU32,
    buffer_frames_max: AtomicU32,
    intervals_us: Box<[AtomicU32]>,
    intervals_len: AtomicUsize,
    errors: Mutex<Vec<String>>,
    notes: Mutex<Vec<String>>,
}

impl Shared {
    /// `max_intervals` is how many times between callbacks there is room to remember.
    pub fn new(max_intervals: usize) -> Self {
        Shared {
            frames_rendered: AtomicU64::new(0),
            callbacks: AtomicU64::new(0),
            finished: AtomicBool::new(false),
            underruns: AtomicU64::new(0),
            buffer_frames_min: AtomicU32::new(u32::MAX),
            buffer_frames_max: AtomicU32::new(0),
            intervals_us: (0..max_intervals).map(|_| AtomicU32::new(0)).collect(),
            intervals_len: AtomicUsize::new(0),
            errors: Mutex::new(Vec::new()),
            notes: Mutex::new(Vec::new()),
        }
    }

    /// Smallest and largest buffer the device asked for, in frames; zeros if it never asked.
    pub fn buffer_frames(&self) -> (u32, u32) {
        if self.callbacks.load(Ordering::Relaxed) == 0 {
            return (0, 0);
        }
        (
            self.buffer_frames_min.load(Ordering::Relaxed),
            self.buffer_frames_max.load(Ordering::Relaxed),
        )
    }

    /// Time between consecutive output callbacks, in milliseconds, oldest first.
    pub fn callback_intervals_ms(&self) -> Vec<f64> {
        let count = self
            .intervals_len
            .load(Ordering::Relaxed)
            .min(self.intervals_us.len());
        self.intervals_us[..count]
            .iter()
            .map(|cell| cell.load(Ordering::Relaxed) as f64 / 1_000.0)
            .collect()
    }

    /// For the backend's error callback, which is not the real-time data callback.
    pub fn record_error(&self, stream: &str, is_xrun: bool, message: String) {
        if is_xrun {
            self.underruns.fetch_add(1, Ordering::Relaxed);
        }
        if let Ok(mut errors) = self.errors.lock() {
            if errors.len() < MAX_STREAM_ERRORS {
                errors.push(format!("{stream}: {message}"));
            }
        }
    }

    /// Something the backend said that does not make the run invalid.
    pub fn record_note(&self, stream: &str, message: String) {
        if let Ok(mut notes) = self.notes.lock() {
            if notes.len() < MAX_STREAM_ERRORS {
                notes.push(format!("{stream}: {message}"));
            }
        }
    }

    pub fn notes(&self) -> Vec<String> {
        self.notes
            .lock()
            .map(|notes| notes.clone())
            .unwrap_or_default()
    }

    pub fn stream_errors(&self) -> Vec<String> {
        self.errors
            .lock()
            .map(|errors| errors.clone())
            .unwrap_or_default()
    }
}

pub struct LtcSettings {
    /// Timecode frame number that plays at sample 0.
    pub origin_frame: u64,
    pub sample_rate: u32,
    pub rate: FrameRate,
    pub amplitude: f32,
}

/// Renders the probe signal for the output callback. Owned by that callback.
pub struct Renderer {
    music: Box<dyn Music>,
    map: Vec<ChannelSource>,
    ltc_settings: LtcSettings,
    /// Frames to play before going silent.
    total_frames: i64,
    /// The master clock: frames handed to the device since the stream started.
    position: i64,
    last_callback: Option<Instant>,
    left: Vec<f32>,
    right: Vec<f32>,
    ltc: Vec<f32>,
    mixed: Vec<f32>,
    shared: Arc<Shared>,
}

impl Renderer {
    pub fn new(
        music: Box<dyn Music>,
        map: Vec<ChannelSource>,
        ltc_settings: LtcSettings,
        seconds: u32,
        shared: Arc<Shared>,
    ) -> Self {
        Renderer {
            total_frames: seconds as i64 * ltc_settings.sample_rate as i64,
            position: 0,
            last_callback: None,
            left: vec![0.0; MAX_BLOCK_FRAMES],
            right: vec![0.0; MAX_BLOCK_FRAMES],
            ltc: vec![0.0; MAX_BLOCK_FRAMES],
            mixed: vec![0.0; MAX_BLOCK_FRAMES * map.len()],
            music,
            map,
            ltc_settings,
            shared,
        }
    }

    /// Channels in the interleaved output.
    pub fn channels(&self) -> usize {
        self.map.len()
    }

    /// Renders one device callback of `frames` frames, `now` being when the callback started.
    /// `write(offset, block)` receives the interleaved samples in order; `offset` counts samples
    /// from the start of the device buffer. Does not allocate or lock.
    pub fn render(&mut self, frames: usize, now: Instant, mut write: impl FnMut(usize, &[f32])) {
        if let Some(previous) = self.last_callback.replace(now) {
            let slot = self.shared.intervals_len.fetch_add(1, Ordering::Relaxed);
            if let Some(cell) = self.shared.intervals_us.get(slot) {
                let micros = now.saturating_duration_since(previous).as_micros();
                cell.store(micros.min(u32::MAX as u128) as u32, Ordering::Relaxed);
            }
        }
        self.shared.callbacks.fetch_add(1, Ordering::Relaxed);
        let buffer = frames.min(u32::MAX as usize) as u32;
        self.shared
            .buffer_frames_min
            .fetch_min(buffer, Ordering::Relaxed);
        self.shared
            .buffer_frames_max
            .fetch_max(buffer, Ordering::Relaxed);

        let channels = self.map.len();
        let mut done = 0;
        while done < frames {
            let n = (frames - done).min(MAX_BLOCK_FRAMES);
            let active = (self.total_frames - self.position).clamp(0, n as i64) as usize;

            self.music
                .fill(self.position, &mut self.left[..n], &mut self.right[..n]);
            render_ltc(
                &mut self.ltc[..n],
                self.position,
                self.ltc_settings.origin_frame,
                self.ltc_settings.sample_rate,
                self.ltc_settings.rate,
                self.ltc_settings.amplitude,
            );
            // Past the requested duration everything is silence.
            self.left[active..n].fill(0.0);
            self.right[active..n].fill(0.0);
            self.ltc[active..n].fill(0.0);

            let mixed = &mut self.mixed[..n * channels];
            mix_interleaved(
                mixed,
                &self.map,
                &self.left[..n],
                &self.right[..n],
                &self.ltc[..n],
            );
            write(done * channels, mixed);

            self.position += n as i64;
            done += n;
            self.shared
                .frames_rendered
                .fetch_add(active as u64, Ordering::Relaxed);
        }
        if self.position >= self.total_frames {
            self.shared.finished.store(true, Ordering::Relaxed);
        }
    }
}

/// Notices an output stream that has stopped asking for audio, e.g. because the device was unplugged.
pub struct StallWatch {
    last_callbacks: u64,
    last_progress: Instant,
    limit: std::time::Duration,
}

impl StallWatch {
    pub fn new(now: Instant, limit: std::time::Duration) -> Self {
        StallWatch {
            last_callbacks: 0,
            last_progress: now,
            limit,
        }
    }

    /// `callbacks` is the running count of output callbacks. True once it has not moved for `limit`.
    pub fn stalled(&mut self, callbacks: u64, now: Instant) -> bool {
        if callbacks != self.last_callbacks {
            self.last_callbacks = callbacks;
            self.last_progress = now;
        }
        now.saturating_duration_since(self.last_progress) >= self.limit
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use timecode::ltc::{dbfs_to_amplitude, render_ltc};
    use timecode::FrameRate;

    use super::*;
    use crate::channel_map::ChannelSource;
    use crate::signal::{ClickTrack, Music};

    const SAMPLE_RATE: u32 = 48_000;
    const ORIGIN_FRAME: u64 = 108_000; // 01:00:00:00 at 30 fps

    fn renderer(map: Vec<ChannelSource>, seconds: u32) -> (Renderer, Arc<Shared>) {
        let shared = Arc::new(Shared::new(1_000));
        let renderer = Renderer::new(
            Box::new(ClickTrack {
                sample_rate: SAMPLE_RATE,
            }),
            map,
            LtcSettings {
                origin_frame: ORIGIN_FRAME,
                sample_rate: SAMPLE_RATE,
                rate: FrameRate::F30,
                amplitude: dbfs_to_amplitude(-18.0),
            },
            seconds,
            shared.clone(),
        );
        (renderer, shared)
    }

    /// Runs one device callback of `frames` frames and returns the interleaved output.
    fn callback(renderer: &mut Renderer, frames: usize, now: Instant) -> Vec<f32> {
        let mut out = vec![9.0; frames * renderer.channels()];
        renderer.render(frames, now, |offset, block| {
            out[offset..offset + block.len()].copy_from_slice(block)
        });
        out
    }

    fn channel(interleaved: &[f32], channels: usize, index: usize) -> Vec<f32> {
        interleaved
            .iter()
            .skip(index)
            .step_by(channels)
            .copied()
            .collect()
    }

    fn expected_ltc(first_sample: i64, frames: usize) -> Vec<f32> {
        let mut ltc = vec![0.0; frames];
        render_ltc(
            &mut ltc,
            first_sample,
            ORIGIN_FRAME,
            SAMPLE_RATE,
            FrameRate::F30,
            dbfs_to_amplitude(-18.0),
        );
        ltc
    }

    fn expected_left(first_sample: i64, frames: usize) -> Vec<f32> {
        let (mut left, mut right) = (vec![0.0; frames], vec![0.0; frames]);
        ClickTrack {
            sample_rate: SAMPLE_RATE,
        }
        .fill(first_sample, &mut left, &mut right);
        left
    }

    #[test]
    fn a_callback_larger_than_one_block_is_rendered_without_a_seam() {
        let frames = MAX_BLOCK_FRAMES * 2 + 1_234;
        let (mut renderer, _) = renderer(vec![ChannelSource::Left, ChannelSource::Ltc], 10);
        let out = callback(&mut renderer, frames, Instant::now());
        assert_eq!(channel(&out, 2, 0), expected_left(0, frames));
        assert_eq!(channel(&out, 2, 1), expected_ltc(0, frames));
    }

    #[test]
    fn the_position_carries_from_one_callback_to_the_next() {
        let (mut renderer, _) = renderer(vec![ChannelSource::Ltc], 10);
        let now = Instant::now();
        let mut out = callback(&mut renderer, 300, now);
        out.extend(callback(&mut renderer, 500, now));
        assert_eq!(out, expected_ltc(0, 800));
    }

    #[test]
    fn every_channel_of_the_map_is_written() {
        let map = vec![
            ChannelSource::Mute,
            ChannelSource::Ltc,
            ChannelSource::Mute,
            ChannelSource::Left,
        ];
        let (mut renderer, _) = renderer(map, 10);
        assert_eq!(renderer.channels(), 4);
        let out = callback(&mut renderer, 480, Instant::now());
        assert!(channel(&out, 4, 0).iter().all(|s| *s == 0.0));
        assert_eq!(channel(&out, 4, 1), expected_ltc(0, 480));
        assert!(channel(&out, 4, 2).iter().all(|s| *s == 0.0));
        assert_eq!(channel(&out, 4, 3), expected_left(0, 480));
    }

    #[test]
    fn output_is_silent_after_the_requested_duration() {
        let one_second = SAMPLE_RATE as usize;
        let (mut renderer, shared) = renderer(vec![ChannelSource::Left, ChannelSource::Ltc], 1);
        let out = callback(&mut renderer, one_second + 1_000, Instant::now());
        assert_eq!(
            channel(&out, 2, 1)[..one_second],
            expected_ltc(0, one_second)[..]
        );
        assert!(out[one_second * 2..].iter().all(|s| *s == 0.0));
        assert_eq!(shared.frames_rendered.load(Ordering::Relaxed), 48_000);
    }

    #[test]
    fn finished_is_set_only_once_the_whole_duration_has_played() {
        let (mut renderer, shared) = renderer(vec![ChannelSource::Ltc], 1);
        let now = Instant::now();
        callback(&mut renderer, 47_999, now);
        assert!(!shared.finished.load(Ordering::Relaxed));
        assert_eq!(shared.frames_rendered.load(Ordering::Relaxed), 47_999);
        callback(&mut renderer, 1, now);
        assert!(shared.finished.load(Ordering::Relaxed));
        // Callbacks after the end keep producing silence and do not count as rendered audio.
        let out = callback(&mut renderer, 256, now);
        assert!(out.iter().all(|s| *s == 0.0));
        assert_eq!(shared.frames_rendered.load(Ordering::Relaxed), 48_000);
    }

    #[test]
    fn counts_callbacks_buffer_sizes_and_the_time_between_callbacks() {
        let (mut renderer, shared) = renderer(vec![ChannelSource::Ltc], 10);
        let start = Instant::now();
        callback(&mut renderer, 512, start);
        callback(&mut renderer, 256, start + Duration::from_micros(10_500));
        callback(&mut renderer, 1_024, start + Duration::from_micros(16_000));
        assert_eq!(shared.callbacks.load(Ordering::Relaxed), 3);
        assert_eq!(shared.buffer_frames(), (256, 1_024));
        assert_eq!(shared.callback_intervals_ms(), vec![10.5, 5.5]);
    }

    #[test]
    fn buffer_sizes_are_zero_when_no_callback_ever_ran() {
        assert_eq!(Shared::new(10).buffer_frames(), (0, 0));
    }

    #[test]
    fn intervals_beyond_the_reserved_room_are_dropped_not_written_out_of_bounds() {
        let shared = Arc::new(Shared::new(2));
        let mut renderer = Renderer::new(
            Box::new(ClickTrack {
                sample_rate: SAMPLE_RATE,
            }),
            vec![ChannelSource::Ltc],
            LtcSettings {
                origin_frame: ORIGIN_FRAME,
                sample_rate: SAMPLE_RATE,
                rate: FrameRate::F30,
                amplitude: 0.1,
            },
            10,
            shared.clone(),
        );
        let start = Instant::now();
        for i in 0..5 {
            callback(&mut renderer, 64, start + Duration::from_millis(i));
        }
        assert_eq!(shared.callback_intervals_ms(), vec![1.0, 1.0]);
        assert_eq!(shared.callbacks.load(Ordering::Relaxed), 5);
    }

    #[test]
    fn an_xrun_error_counts_as_an_underrun_and_is_listed() {
        let shared = Shared::new(10);
        shared.record_error("output", true, "buffer underrun".to_string());
        shared.record_error("output", false, "device unplugged".to_string());
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 1);
        assert_eq!(
            shared.stream_errors(),
            vec![
                "output: buffer underrun".to_string(),
                "output: device unplugged".to_string()
            ]
        );
    }

    #[test]
    fn the_error_list_is_capped_but_underruns_keep_counting() {
        let shared = Shared::new(10);
        for i in 0..MAX_STREAM_ERRORS + 50 {
            shared.record_error("output", true, format!("xrun {i}"));
        }
        assert_eq!(shared.stream_errors().len(), MAX_STREAM_ERRORS);
        assert_eq!(
            shared.underruns.load(Ordering::Relaxed),
            MAX_STREAM_ERRORS as u64 + 50
        );
    }

    #[test]
    fn a_stream_whose_callbacks_keep_coming_is_not_stalled() {
        let start = Instant::now();
        let mut watch = StallWatch::new(start, Duration::from_secs(5));
        for second in 1..=20u64 {
            assert!(!watch.stalled(second * 100, start + Duration::from_secs(second)));
        }
    }

    #[test]
    fn a_stream_with_no_new_callback_for_the_limit_is_stalled() {
        let start = Instant::now();
        let mut watch = StallWatch::new(start, Duration::from_secs(5));
        assert!(!watch.stalled(40, start + Duration::from_secs(1)));
        assert!(!watch.stalled(40, start + Duration::from_millis(5_999)));
        assert!(watch.stalled(40, start + Duration::from_secs(6)));
    }

    #[test]
    fn a_stream_that_never_starts_is_stalled_after_the_limit() {
        let start = Instant::now();
        let mut watch = StallWatch::new(start, Duration::from_secs(5));
        assert!(!watch.stalled(0, start + Duration::from_secs(4)));
        assert!(watch.stalled(0, start + Duration::from_secs(5)));
    }

    #[test]
    fn notes_are_kept_apart_from_stream_errors() {
        let shared = Shared::new(10);
        shared.record_note("output", "real-time priority refused".to_string());
        assert_eq!(
            shared.notes(),
            vec!["output: real-time priority refused".to_string()]
        );
        assert!(shared.stream_errors().is_empty());
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 0);
    }
}
