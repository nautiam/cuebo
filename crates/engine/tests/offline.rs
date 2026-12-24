//! The playback core rendered offline: every sample checked, no audio device.

use std::sync::Arc;

use cuebo_engine::{
    default_routing, ChannelSource, Command, Core, LoadedTrack, Media, Music, Status, MAX_CHANNELS,
};
use timecode::ltc::{dbfs_to_amplitude, render_ltc, LtcDecoder};
use timecode::{frame_at_sample, sample_at_frame, wrap_frame, FrameRate, Timecode};

use ChannelSource::{Left, Ltc, Mono, Mute, Right};

const SR: u32 = 48_000;

/// 1.0 on the first sample of every frame, 0 elsewhere, for `seconds` of music.
fn pulses(sr: u32, rate: FrameRate, seconds: u32) -> Media {
    let len = (sr * seconds) as usize;
    let mut left = vec![0.0; len];
    let mut frame = 0;
    loop {
        let at = sample_at_frame(frame, sr, rate) as usize;
        if at >= len {
            break;
        }
        left[at] = 1.0;
        frame += 1;
    }
    Media {
        sample_rate: sr,
        right: left.clone().into_boxed_slice(),
        left: left.into_boxed_slice(),
    }
}

fn constant(sr: u32, seconds: u32, left: f32, right: f32) -> Media {
    let len = (sr * seconds) as usize;
    Media {
        sample_rate: sr,
        left: vec![left; len].into_boxed_slice(),
        right: vec![right; len].into_boxed_slice(),
    }
}

fn track(
    rate: FrameRate,
    offset: &str,
    pre_roll_seconds: f64,
    media: Option<Media>,
) -> Arc<LoadedTrack> {
    let sr = media.as_ref().map_or(SR, |media| media.sample_rate);
    let frames = media.as_ref().map_or(0, |media| media.left.len() as i64);
    Arc::new(LoadedTrack {
        id: "t".into(),
        media: media.map(Music::from),
        frames,
        pre_roll: (pre_roll_seconds * f64::from(sr)).round() as i64,
        rate,
        offset_frames: Timecode::parse(offset, rate)
            .unwrap()
            .to_frame_number(rate)
            .unwrap(),
        aux: [None, None],
        mix: [cuebo_engine::SlotMix::default(); 3],
    })
}

fn routing(map: &[ChannelSource]) -> Command {
    let mut all = [Mute; MAX_CHANNELS];
    all[..map.len()].copy_from_slice(map);
    Command::Routing(all)
}

fn core(sr: u32, map: &[ChannelSource]) -> Core {
    let mut core = Core::new(sr, map.len());
    core.apply(routing(map));
    core.apply(Command::Gains {
        music: 1.0,
        ltc: 0.5,
    });
    core
}

/// Renders `frames` frames and splits them by channel.
fn render(core: &mut Core, channels: usize, frames: usize) -> Vec<Vec<f32>> {
    let mut out = vec![f32::NAN; frames * channels];
    core.render(&mut out);
    (0..channels)
        .map(|channel| {
            out.iter()
                .skip(channel)
                .step_by(channels)
                .copied()
                .collect()
        })
        .collect()
}

fn ramp(sr: u32) -> usize {
    (sr / 200) as usize
}

/// Decodes LTC rendered from engine position `start` and checks every frame against the
/// samples it should sit on. Returns the music frame numbers decoded, in order.
fn check_ltc(ltc: &[f32], start: i64, sr: u32, rate: FrameRate, offset: u64) -> Vec<i64> {
    let mut decoder = LtcDecoder::new(sr);
    let decoded = decoder.push(ltc);
    let mut frames = Vec::new();
    for frame in decoded {
        let end = start + frame.end_sample as i64;
        let k = frame_at_sample(end - 1, sr, rate);
        assert_eq!(
            end,
            sample_at_frame(k + 1, sr, rate),
            "frame {k} ends off its edge"
        );
        let expected = Timecode::from_frame_number(wrap_frame(offset as i64 + k, rate), rate);
        assert_eq!(frame.timecode, expected, "frame {k}");
        frames.push(k);
    }
    for pair in frames.windows(2) {
        assert_eq!(pair[1], pair[0] + 1, "frames not consecutive: {frames:?}");
    }
    frames
}

/// The LTC a continuous run from `from` would give, at the test's level of 0.5.
fn ltc_from(from: i64, len: usize, sr: u32, rate: FrameRate, offset: u64) -> Vec<f32> {
    let mut ltc = vec![0.0; len];
    render_ltc(&mut ltc, from, offset, sr, rate, 0.5);
    ltc
}

fn offset(rate: FrameRate, tc: &str) -> u64 {
    Timecode::parse(tc, rate)
        .unwrap()
        .to_frame_number(rate)
        .unwrap()
}

#[test]
fn ltc_frames_start_on_the_music_samples_of_their_frames() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(rate, "01:00:00:00", 0.0, Some(pulses(SR, rate, 3)))),
    });
    core.apply(Command::Play { seq: 2 });
    let out = render(&mut core, 2, 2 * SR as usize);
    let frames = check_ltc(&out[1], 0, SR, rate, offset(rate, "01:00:00:00"));
    assert!(frames.len() >= 58, "{} frames decoded", frames.len());
    for k in 1..60 {
        let at = sample_at_frame(k, SR, rate) as usize;
        assert_eq!(out[0][at], 1.0, "pulse of frame {k}");
        assert_eq!(out[0][at - 1], 0.0);
        assert_eq!(out[0][at + 1], 0.0);
    }
}

#[test]
fn every_rate_and_both_common_sample_rates_stay_locked() {
    for rate in FrameRate::ALL {
        for sr in [44_100, 48_000] {
            let mut core = core(sr, &[Left, Ltc]);
            core.apply(Command::Load {
                seq: 1,
                track: Some(track(rate, "10:00:00:00", 0.0, Some(pulses(sr, rate, 4)))),
            });
            core.apply(Command::Play { seq: 2 });
            let out = render(&mut core, 2, 3 * sr as usize);
            let frames = check_ltc(&out[1], 0, sr, rate, offset(rate, "10:00:00:00"));
            assert!(
                frames.len() as u32 >= 3 * rate.nominal_fps() - 3,
                "{rate:?} {sr}"
            );
            let mut k = 1;
            while sample_at_frame(k, sr, rate) < 3 * i64::from(sr) {
                assert_eq!(
                    out[0][sample_at_frame(k, sr, rate) as usize],
                    1.0,
                    "{rate:?} {sr} {k}"
                );
                k += 1;
            }
        }
    }
}

#[test]
fn drop_frame_skips_the_right_numbers() {
    let rate = FrameRate::F2997Df;
    let mut core = core(SR, &[Left, Ltc]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(rate, "00:00:59:20", 0.0, Some(pulses(SR, rate, 2)))),
    });
    core.apply(Command::Play { seq: 2 });
    let out = render(&mut core, 2, SR as usize);
    let mut decoder = LtcDecoder::new(SR);
    let names: Vec<String> = decoder
        .push(&out[1])
        .iter()
        .map(|f| f.timecode.to_string())
        .collect();
    let at = names
        .iter()
        .position(|name| name == "00:00:59:29")
        .expect("59:29 decoded");
    assert_eq!(names[at + 1], "00:01:00:02");
    assert!(decoder.push(&[]).is_empty());
    check_ltc(&out[1], 0, SR, rate, offset(rate, "00:00:59:20"));
}

#[test]
fn pre_roll_counts_up_to_the_offset_in_silence() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(rate, "01:00:00:00", 2.0, Some(pulses(SR, rate, 3)))),
    });
    core.apply(Command::Play { seq: 2 });
    assert_eq!(core.snapshot().position, -2 * i64::from(SR));
    let out = render(&mut core, 2, 3 * SR as usize);
    let frames = check_ltc(
        &out[1],
        -2 * i64::from(SR),
        SR,
        rate,
        offset(rate, "01:00:00:00"),
    );
    // A fresh decoder needs the first frame to lock on, so frame -60 itself is not reported.
    assert!(frames.contains(&-59) && frames.contains(&0), "{frames:?}");
    let start = -2 * i64::from(SR);
    let whole = ltc_from(start, out[1].len(), SR, rate, offset(rate, "01:00:00:00"));
    assert_eq!(out[1], whole);
    assert!(out[0][..2 * SR as usize].iter().all(|&s| s == 0.0));
    assert_eq!(out[0][2 * SR as usize], 1.0);
}

#[test]
fn pre_roll_before_midnight_wraps() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(rate, "00:00:00:00", 1.0, Some(pulses(SR, rate, 2)))),
    });
    core.apply(Command::Play { seq: 2 });
    let out = render(&mut core, 2, 2 * SR as usize);
    let mut decoder = LtcDecoder::new(SR);
    let first = decoder.push(&out[1])[0].timecode;
    assert_eq!((first.hours, first.minutes, first.seconds), (23, 59, 59));
    check_ltc(&out[1], -i64::from(SR), SR, rate, 0);
}

#[test]
fn a_seek_restarts_ltc_on_a_frame_edge() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(rate, "01:00:00:00", 0.0, Some(pulses(SR, rate, 10)))),
    });
    core.apply(Command::Play { seq: 2 });
    render(&mut core, 2, SR as usize);
    let to = sample_at_frame(100, SR, rate) + 700;
    core.apply(Command::Seek {
        seq: 3,
        position: to,
    });
    let out = render(&mut core, 2, SR as usize);
    let edge = sample_at_frame(101, SR, rate);
    let silent = (edge - to) as usize;
    assert!(out[1][..silent].iter().all(|&s| s == 0.0));
    let rest = ltc_from(
        edge,
        out[1].len() - silent,
        SR,
        rate,
        offset(rate, "01:00:00:00"),
    );
    assert_eq!(out[1][silent..], rest[..]);
    // Decoding skips the frame it locks on, so the first frame reported is 102.
    let frames = check_ltc(&out[1], to, SR, rate, offset(rate, "01:00:00:00"));
    assert_eq!(frames[0], 102);
}

#[test]
fn a_seek_onto_a_frame_edge_starts_ltc_at_once() {
    let rate = FrameRate::F25;
    let mut core = core(SR, &[Left, Ltc]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(rate, "01:00:00:00", 0.0, Some(pulses(SR, rate, 10)))),
    });
    core.apply(Command::Play { seq: 2 });
    render(&mut core, 2, 1000);
    let to = sample_at_frame(100, SR, rate);
    core.apply(Command::Seek {
        seq: 3,
        position: to,
    });
    let out = render(&mut core, 2, SR as usize);
    let whole = ltc_from(to, out[1].len(), SR, rate, offset(rate, "01:00:00:00"));
    assert_eq!(out[1], whole);
    let frames = check_ltc(&out[1], to, SR, rate, offset(rate, "01:00:00:00"));
    assert_eq!(frames[0], 101);
}

#[test]
fn paused_and_stopped_are_silent() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Right, Ltc]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(
            rate,
            "01:00:00:00",
            0.0,
            Some(constant(SR, 5, 1.0, 1.0)),
        )),
    });
    let out = render(&mut core, 3, 4800);
    assert!(out.iter().flatten().all(|&s| s == 0.0));
    assert_eq!(core.snapshot().position, 0);
    core.apply(Command::Play { seq: 2 });
    render(&mut core, 3, 4800);
    core.apply(Command::Pause { seq: 3 });
    render(&mut core, 3, ramp(SR));
    let at = core.snapshot().position;
    let out = render(&mut core, 3, 4800);
    assert!(out.iter().flatten().all(|&s| s == 0.0));
    assert_eq!(core.snapshot().position, at);
    assert_eq!(core.snapshot().status, Status::Paused);
}

#[test]
fn pause_fades_the_music_and_cuts_ltc() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(
            rate,
            "01:00:00:00",
            0.0,
            Some(constant(SR, 5, 1.0, 1.0)),
        )),
    });
    core.apply(Command::Play { seq: 2 });
    render(&mut core, 2, SR as usize / 2);
    core.apply(Command::Pause { seq: 3 });
    let at = core.snapshot().position;
    let out = render(&mut core, 2, 1000);
    assert!(out[0][0] > 0.99);
    assert!(out[0].windows(2).all(|pair| pair[1] <= pair[0]));
    assert!(out[0][ramp(SR) - 1] > 0.0);
    assert!(out[0][ramp(SR)..].iter().all(|&s| s == 0.0));
    assert!(out[1].iter().all(|&s| s == 0.0));
    assert_eq!(core.snapshot().position, at);
}

#[test]
fn play_fades_the_music_in() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(
            rate,
            "01:00:00:00",
            0.0,
            Some(constant(SR, 5, 1.0, 1.0)),
        )),
    });
    core.apply(Command::Play { seq: 2 });
    let out = render(&mut core, 2, 1000);
    assert!(out[0][0] < 0.01);
    assert!(out[0].windows(2).all(|pair| pair[1] >= pair[0]));
    assert!(out[0][ramp(SR) - 2] < 1.0);
    assert!(out[0][ramp(SR)..].iter().all(|&s| s == 1.0));
    assert_ne!(out[1][0], 0.0, "LTC has no ramp");
}

#[test]
fn the_end_stops_and_play_starts_over() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(
            rate,
            "01:00:00:00",
            0.5,
            Some(constant(SR, 1, 1.0, 1.0)),
        )),
    });
    core.apply(Command::Seek {
        seq: 2,
        position: 0,
    });
    core.apply(Command::Play { seq: 3 });
    let out = render(&mut core, 2, SR as usize + 1000);
    let snapshot = core.snapshot();
    assert_eq!(
        (snapshot.status, snapshot.position),
        (Status::Stopped, i64::from(SR))
    );
    assert!(out
        .iter()
        .all(|channel| channel[SR as usize..].iter().all(|&s| s == 0.0)));
    core.apply(Command::Play { seq: 4 });
    let snapshot = core.snapshot();
    assert_eq!(
        (snapshot.status, snapshot.position),
        (Status::Playing, -i64::from(SR) / 2)
    );
}

#[test]
fn return_to_start_goes_back_to_where_play_began() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(
            rate,
            "01:00:00:00",
            0.0,
            Some(constant(SR, 1, 1.0, 1.0)),
        )),
    });
    core.apply(Command::ReturnToStart {
        seq: 2,
        enabled: true,
    });
    core.apply(Command::Seek {
        seq: 3,
        position: 10_000,
    });
    core.apply(Command::Play { seq: 4 });
    render(&mut core, 2, 9600);
    core.apply(Command::Pause { seq: 5 });
    assert_eq!(
        (core.snapshot().status, core.snapshot().position),
        (Status::Paused, 10_000)
    );
    core.apply(Command::Play { seq: 6 });
    render(&mut core, 2, SR as usize);
    assert_eq!(
        (core.snapshot().status, core.snapshot().position),
        (Status::Stopped, 10_000)
    );
    core.apply(Command::Play { seq: 7 });
    render(&mut core, 2, 4800);
    core.apply(Command::Seek {
        seq: 8,
        position: 20_000,
    });
    render(&mut core, 2, 4800);
    core.apply(Command::Pause { seq: 9 });
    assert_eq!(core.snapshot().position, 20_000);
    core.apply(Command::ReturnToStart {
        seq: 10,
        enabled: false,
    });
    core.apply(Command::Play { seq: 11 });
    render(&mut core, 2, 4800);
    core.apply(Command::Pause { seq: 12 });
    assert_eq!(core.snapshot().position, 24_800);
}

#[test]
fn seek_is_clamped() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(
            rate,
            "01:00:00:00",
            1.0,
            Some(constant(SR, 2, 1.0, 1.0)),
        )),
    });
    core.apply(Command::Seek {
        seq: 2,
        position: -1_000_000_000,
    });
    assert_eq!(core.snapshot().position, -i64::from(SR));
    core.apply(Command::Seek {
        seq: 3,
        position: 1 << 50,
    });
    assert_eq!(core.snapshot().position, 2 * i64::from(SR));
}

#[test]
fn play_without_music_is_ignored() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    core.apply(Command::Play { seq: 1 });
    assert_eq!(core.snapshot().status, Status::Stopped);
    let no_media = Arc::new(LoadedTrack {
        frames: 48_000,
        ..Arc::into_inner(track(rate, "01:00:00:00", 0.0, None)).unwrap()
    });
    core.apply(Command::Load {
        seq: 2,
        track: Some(no_media),
    });
    core.apply(Command::Play { seq: 3 });
    assert_eq!(core.snapshot().status, Status::Stopped);
    let empty = track(rate, "01:00:00:00", 0.0, Some(constant(SR, 0, 1.0, 1.0)));
    core.apply(Command::Load {
        seq: 4,
        track: Some(empty),
    });
    core.apply(Command::Play { seq: 5 });
    assert_eq!(core.snapshot().status, Status::Stopped);
    assert_eq!(core.snapshot().seq, 5);
    let out = render(&mut core, 2, 4800);
    assert!(out.iter().flatten().all(|&s| s == 0.0));
}

#[test]
fn two_channel_device_gets_mono_and_ltc() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Mono, Ltc]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(
            rate,
            "01:00:00:00",
            0.0,
            Some(constant(SR, 2, 1.0, 0.5)),
        )),
    });
    core.apply(Command::Play { seq: 2 });
    let out = render(&mut core, 2, SR as usize);
    assert!(out[0][ramp(SR)..].iter().all(|&s| s == 0.75));
    assert!(!check_ltc(&out[1], 0, SR, rate, offset(rate, "01:00:00:00")).is_empty());
}

#[test]
fn unrouted_channels_are_silent() {
    let rate = FrameRate::F30;
    let mut core = Core::new(SR, 8);
    let mut routes = [Mute; MAX_CHANNELS];
    routes[..8].copy_from_slice(&default_routing(8));
    core.apply(Command::Routing(routes));
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(
            rate,
            "01:00:00:00",
            0.0,
            Some(constant(SR, 2, 1.0, 0.5)),
        )),
    });
    core.apply(Command::Play { seq: 2 });
    let out = render(&mut core, 8, SR as usize);
    assert_eq!(
        (out[0][SR as usize - 1], out[1][SR as usize - 1]),
        (1.0, 0.5)
    );
    assert!(out[2..].iter().flatten().all(|&s| s == 0.0));
}

#[test]
fn default_routing_follows_the_channel_count() {
    assert_eq!(default_routing(1), vec![Mono]);
    assert_eq!(default_routing(2), vec![Left, Right]);
    assert_eq!(default_routing(4), vec![Left, Right, Mute, Mute]);
}

#[test]
fn ltc_level_and_mute() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    let amplitude = dbfs_to_amplitude(-18.0);
    core.apply(Command::Gains {
        music: 1.0,
        ltc: amplitude,
    });
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(
            rate,
            "01:00:00:00",
            0.0,
            Some(constant(SR, 2, 1.0, 1.0)),
        )),
    });
    core.apply(Command::Play { seq: 2 });
    let out = render(&mut core, 2, SR as usize / 2);
    assert!(out[1].iter().all(|&s| s.abs() == amplitude));
    core.apply(Command::Gains {
        music: 1.0,
        ltc: 0.0,
    });
    let out = render(&mut core, 2, SR as usize / 2);
    assert!(out[1].iter().all(|&s| s == 0.0));
}

#[test]
fn volume_changes_do_not_step() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(
            rate,
            "01:00:00:00",
            0.0,
            Some(constant(SR, 3, 1.0, 1.0)),
        )),
    });
    core.apply(Command::Play { seq: 2 });
    let mut music = Vec::new();
    music.extend(render(&mut core, 2, SR as usize / 2).swap_remove(0));
    core.apply(Command::Gains {
        music: 0.25,
        ltc: 0.5,
    });
    for _ in 0..100 {
        music.extend(render(&mut core, 2, 64).swap_remove(0));
    }
    music.extend(render(&mut core, 2, 20).swap_remove(0));
    for pair in music[ramp(SR)..].windows(2) {
        assert!(
            (pair[1] - pair[0]).abs() <= 0.01,
            "{} -> {}",
            pair[0],
            pair[1]
        );
    }
    assert_eq!(*music.last().unwrap(), 0.25);
}

#[test]
fn volume_set_in_silence_holds_from_the_first_sample() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(
            rate,
            "01:00:00:00",
            0.0,
            Some(constant(SR, 3, 1.0, 1.0)),
        )),
    });
    core.apply(Command::Gains {
        music: 0.0,
        ltc: 0.5,
    });
    render(&mut core, 2, 4800);
    core.apply(Command::Play { seq: 2 });
    let music = render(&mut core, 2, 4800).swap_remove(0);
    assert!(music.iter().all(|&s| s == 0.0), "muted music was heard");

    // Changed while the pause fades out, played again after the fade is over.
    core.apply(Command::Gains {
        music: 1.0,
        ltc: 0.5,
    });
    render(&mut core, 2, 4800);
    core.apply(Command::Pause { seq: 3 });
    core.apply(Command::Gains {
        music: 0.25,
        ltc: 0.5,
    });
    render(&mut core, 2, 4800);
    core.apply(Command::Play { seq: 4 });
    let music = render(&mut core, 2, 4800).swap_remove(0);
    for (i, &s) in music.iter().enumerate() {
        assert!(s <= 0.25, "sample {i} is {s}, above the volume");
    }
    assert_eq!(*music.last().unwrap(), 0.25);
}

#[test]
fn one_render_call_may_be_larger_than_a_block() {
    let rate = FrameRate::F2997Df;
    let make = || {
        let mut core = core(SR, &[Left, Right, Ltc]);
        core.apply(Command::Load {
            seq: 1,
            track: Some(track(rate, "01:00:00:00", 0.3, Some(pulses(SR, rate, 2)))),
        });
        core.apply(Command::Play { seq: 2 });
        core
    };
    let mut whole = make();
    let mut once = vec![0.0; 20_000 * 3];
    whole.render(&mut once);
    let mut pieces = make();
    let mut parts = vec![0.0; 20_000 * 3];
    for chunk in parts.chunks_mut(256 * 3) {
        pieces.render(chunk);
    }
    assert_eq!(once, parts);
    assert_eq!(whole.snapshot(), pieces.snapshot());
}

#[test]
fn generation_and_seq_follow_the_commands() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    let g = |core: &Core| core.snapshot().generation;
    let start = g(&core);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(
            rate,
            "01:00:00:00",
            0.0,
            Some(constant(SR, 1, 1.0, 1.0)),
        )),
    });
    assert_eq!((g(&core), core.snapshot().seq), (start + 1, 1));
    core.apply(Command::Play { seq: 2 });
    assert_eq!((g(&core), core.snapshot().seq), (start + 2, 2));
    core.apply(Command::Seek {
        seq: 3,
        position: 100,
    });
    assert_eq!(g(&core), start + 3);
    core.apply(Command::Gains {
        music: 0.5,
        ltc: 0.5,
    });
    assert_eq!((g(&core), core.snapshot().seq), (start + 3, 3));
    core.apply(Command::Halt);
    let snapshot = core.snapshot();
    assert_eq!(
        (snapshot.status, snapshot.seq, snapshot.generation),
        (Status::Paused, 3, start + 4)
    );
    core.apply(Command::Play { seq: 4 });
    render(&mut core, 2, SR as usize);
    let snapshot = core.snapshot();
    assert_eq!(
        (snapshot.status, snapshot.seq, snapshot.generation),
        (Status::Stopped, 4, start + 6)
    );
}

#[test]
fn load_hands_back_the_old_track() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    let first = track(rate, "01:00:00:00", 0.0, Some(constant(SR, 1, 1.0, 1.0)));
    let second = track(rate, "02:00:00:00", 0.0, Some(constant(SR, 1, 1.0, 1.0)));
    assert!(core
        .apply(Command::Load {
            seq: 1,
            track: Some(first.clone())
        })
        .iter()
        .all(Option::is_none));
    let [old, no_next] = core.apply(Command::Load {
        seq: 2,
        track: Some(second.clone()),
    });
    assert!(no_next.is_none());
    let old = old.unwrap();
    assert!(Arc::ptr_eq(&old, &first));
    drop(old);
    assert_eq!(
        (Arc::strong_count(&first), Arc::strong_count(&second)),
        (1, 2)
    );
    let [old, _] = core.apply(Command::Load {
        seq: 3,
        track: None,
    });
    assert!(Arc::ptr_eq(&old.unwrap(), &second));
}

#[test]
fn a_buffer_cut_mid_frame_is_filled_and_does_not_panic() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Right, Ltc]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(track(
            rate,
            "01:00:00:00",
            0.0,
            Some(constant(SR, 1, 1.0, 1.0)),
        )),
    });
    core.apply(Command::Play { seq: 2 });
    for len in [1, 2, 7, 3 * 100 + 2] {
        let mut out = vec![f32::NAN; len];
        core.render(&mut out);
        let whole = len / 3 * 3;
        assert!(out[..whole].iter().all(|s| s.is_finite()), "len {len}");
        assert!(out[whole..].iter().all(|&s| s == 0.0), "len {len}");
    }
}

#[test]
fn a_retime_moves_ltc_to_the_new_offset_on_the_next_frame_edge_and_keeps_the_music() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    let music = Arc::new(pulses(SR, rate, 10));
    let timed = |tc: &str| {
        Arc::new(LoadedTrack {
            id: "t".into(),
            media: Some(Music::Memory(music.clone())),
            frames: music.left.len() as i64,
            pre_roll: 0,
            rate,
            offset_frames: offset(rate, tc),
            aux: [None, None],
            mix: [cuebo_engine::SlotMix::default(); 3],
        })
    };
    let first = timed("01:00:00:00");
    core.apply(Command::Load {
        seq: 1,
        track: Some(first.clone()),
    });
    core.apply(Command::Play { seq: 2 });
    let at = sample_at_frame(100, SR, rate) + 700;
    render(&mut core, 2, at as usize);
    let generation = core.snapshot().generation;

    let [old, none] = core.apply(Command::Retime {
        track: timed("01:00:30:00"),
        plays_on: true,
    });
    assert!(Arc::ptr_eq(&old.unwrap(), &first) && none.is_none());
    assert_eq!(
        core.snapshot().generation,
        generation,
        "no break in the sound"
    );
    let out = render(&mut core, 2, SR as usize);
    // The music goes on from where it was, unfaded.
    let pulses_now: Vec<f32> = music.left[at as usize..at as usize + SR as usize].to_vec();
    assert_eq!(out[0], pulses_now);
    let edge = sample_at_frame(101, SR, rate);
    let silent = (edge - at) as usize;
    assert!(out[1][..silent].iter().all(|&s| s == 0.0));
    let rest = ltc_from(
        edge,
        out[1].len() - silent,
        SR,
        rate,
        offset(rate, "01:00:30:00"),
    );
    assert_eq!(out[1][silent..], rest[..]);
}

fn long(seconds: u32) -> Arc<LoadedTrack> {
    let music = Some(constant(SR, seconds, 1.0, 1.0));
    track(FrameRate::F30, "01:00:00:00", 0.0, music)
}

#[test]
fn a_shorter_length_takes_a_paused_track_back_to_its_end_as_a_jump() {
    let mut core = core(SR, &[Left]);
    core.apply(Command::Load {
        seq: 1,
        track: Some(long(3)),
    });
    core.apply(Command::Play { seq: 2 });
    render(&mut core, 1, SR as usize * 2);
    core.apply(Command::Pause { seq: 3 });
    let paused = core.snapshot();
    core.apply(Command::Retime {
        track: long(1),
        plays_on: false,
    });
    let now = core.snapshot();
    assert_eq!((now.status, now.position), (Status::Paused, i64::from(SR)));
    assert_ne!(now.generation, paused.generation);
}

#[test]
fn a_longer_length_just_after_the_end_plays_on_but_not_once_paused_or_where_a_chase_holds() {
    for (plays_on, hold, then) in [
        (true, false, Status::Playing),
        (false, false, Status::Stopped),
        (true, true, Status::Stopped),
    ] {
        let mut core = core(SR, &[Left]);
        core.apply(Command::Load {
            seq: 1,
            track: Some(long(1)),
        });
        core.apply(Command::Play { seq: 2 });
        render(&mut core, 1, SR as usize + 100);
        assert_eq!(core.snapshot().status, Status::Stopped);
        core.apply(Command::HoldAtEnd(hold));
        core.apply(Command::Retime {
            track: long(3),
            plays_on,
        });
        let now = core.snapshot();
        assert_eq!((now.status, now.position), (then, i64::from(SR)));
    }
}

#[test]
fn a_retime_for_another_track_is_handed_back() {
    let rate = FrameRate::F30;
    let mut core = core(SR, &[Left, Ltc]);
    let current = track(rate, "01:00:00:00", 0.0, Some(constant(SR, 1, 1.0, 1.0)));
    core.apply(Command::Load {
        seq: 1,
        track: Some(current.clone()),
    });
    let other = Arc::new(LoadedTrack {
        id: "other".into(),
        media: current.media.clone(),
        frames: current.frames,
        pre_roll: 0,
        rate,
        offset_frames: 0,
        aux: [None, None],
        mix: [cuebo_engine::SlotMix::default(); 3],
    });
    let [back, none] = core.apply(Command::Retime {
        track: other.clone(),
        plays_on: true,
    });
    assert!(Arc::ptr_eq(&back.unwrap(), &other) && none.is_none());
    assert_eq!(Arc::strong_count(&current), 2, "still the current track");
}
