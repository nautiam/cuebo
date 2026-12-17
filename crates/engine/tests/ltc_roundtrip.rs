//! A track exported with its LTC, then scanned the way a dropped file is: the suggestion it
//! gives back is the track's own timing.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use cuebo_engine::export::{export_audio, ExportJob, ExportLayout};
use cuebo_media::scan_ltc;
use timecode::ltc::{suggest_offset, MeasuredRate};
use timecode::{frame_at_sample, sample_at_frame, FrameRate, Timecode};

const SR: u32 = 48_000;
const PRE_ROLL: u64 = 2 * SR as u64;
const SECONDS: u64 = 6;

fn music(dir: &Path) -> PathBuf {
    let path = dir.join("music.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: SR,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..SECONDS * u64::from(SR) {
        let t = i as f32 / SR as f32;
        writer
            .write_sample((f32::sin(t * 220.0 * std::f32::consts::TAU) * 9_000.0) as i16)
            .unwrap();
        writer
            .write_sample((f32::sin(t * 330.0 * std::f32::consts::TAU) * 7_000.0) as i16)
            .unwrap();
    }
    writer.finalize().unwrap();
    path
}

fn one_hour(rate: FrameRate) -> u64 {
    Timecode {
        hours: 1,
        minutes: 0,
        seconds: 0,
        frames: 0,
    }
    .to_frame_number(rate)
    .unwrap()
}

#[test]
fn an_exported_file_scans_back_to_its_own_timecode() {
    let dir = tempfile::tempdir().unwrap();
    let media = music(dir.path());
    for rate in [FrameRate::F25, FrameRate::F2997Df, FrameRate::F30] {
        let start = one_hour(rate);
        let out = dir.path().join(format!("export-{rate:?}.wav"));
        let job = ExportJob {
            media_path: media.clone(),
            frames: SECONDS * u64::from(SR),
            pre_roll_samples: PRE_ROLL,
            frame_rate: rate,
            offset_frames: start,
            ltc_channels: Vec::new(),
            layout: ExportLayout::LtcRight,
            ltc_level_dbfs: -18.0,
            out_path: out.clone(),
        };
        export_audio(&job, &AtomicBool::new(false), &mut |_| {}).unwrap();

        let report = scan_ltc(&out, &AtomicBool::new(false)).unwrap();
        assert!(report.complete, "{rate:?}");
        assert_eq!(report.channels.len(), 1, "{rate:?}: {:?}", report.channels);
        let ltc = &report.channels[0];
        assert_eq!(ltc.channel, 1, "{rate:?}");
        assert_eq!(ltc.rate, MeasuredRate::Known(rate), "{rate:?}");
        assert_eq!(ltc.runs.len(), 1, "{rate:?}: {:?}", ltc.runs);

        // The file's sample 0 is the start of the pre-roll, inside the frame that holds it.
        let held = frame_at_sample(-(PRE_ROLL as i64), SR, rate);
        let file_sample = |frame: i64| sample_at_frame(frame, SR, rate) + PRE_ROLL as i64;
        let first_whole = if file_sample(held) == 0 {
            held
        } else {
            held + 1
        };
        let first = ltc.runs[0].first.to_frame_number(rate).unwrap() as i64 - start as i64;
        assert!(
            (first_whole..=first_whole + 1).contains(&first),
            "{rate:?}: first run starts at frame {first}, the file's first whole frame is {first_whole}"
        );

        let offset = suggest_offset(ltc, SR, rate);
        assert!(offset.consistent, "{rate:?}: {offset:?}");
        assert!(offset.jumps.is_empty(), "{rate:?}: {offset:?}");
        // Frame `start` is where the pre-roll ends.
        let at_start = sample_at_frame(start as i64 - offset.offset_frames as i64, SR, rate)
            + i64::from(offset.phase_samples);
        assert!(
            (at_start - PRE_ROLL as i64).abs() <= 1,
            "{rate:?}: {offset:?} puts {start} at sample {at_start}"
        );
        match rate {
            FrameRate::F25 => {
                assert_eq!(offset.offset_frames, start - 50);
                assert!(offset.phase_samples.abs() <= 1, "{offset:?}");
            }
            FrameRate::F30 => {
                assert_eq!(offset.offset_frames, start - 60);
                assert!(offset.phase_samples.abs() <= 1, "{offset:?}");
            }
            // Two seconds are 59.94 frames: the nearest boundary is 96 samples before the file.
            _ => {
                assert_eq!(offset.offset_frames, start - 60);
                assert!((offset.phase_samples + 96).abs() <= 1, "{offset:?}");
            }
        }
    }
}
