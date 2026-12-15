//! Offline check: render LTC, decode it back, no audio device involved.

use timecode::ltc::{dbfs_to_amplitude, render_ltc, LtcDecoder, DEFAULT_LTC_LEVEL_DBFS};
use timecode::{sample_at_frame, FrameRate, Timecode};

pub struct SelftestResult {
    pub frames_decoded: u64,
    /// Frames that did not follow their predecessor by exactly one, or were not valid timecodes.
    pub frame_errors: u64,
    /// Largest distance between a decoded frame boundary and where the renderer put it.
    pub max_offset_samples: i64,
}

impl SelftestResult {
    pub fn passed(&self) -> bool {
        self.frames_decoded > 0 && self.frame_errors == 0 && self.max_offset_samples <= 1
    }
}

/// Renders `seconds` of LTC starting at 01:00:00:00 and decodes it again.
pub fn run_selftest(sample_rate: u32, rate: FrameRate, seconds: u32) -> SelftestResult {
    let start = Timecode {
        hours: 1,
        minutes: 0,
        seconds: 0,
        frames: 0,
    };
    let origin = start
        .to_frame_number(rate)
        .expect("01:00:00:00 is valid at every rate");
    let day = rate.frames_per_day();
    let amplitude = dbfs_to_amplitude(DEFAULT_LTC_LEVEL_DBFS);

    let mut decoder = LtcDecoder::new(sample_rate);
    let mut chunk = vec![0.0f32; sample_rate as usize];
    let mut result = SelftestResult {
        frames_decoded: 0,
        frame_errors: 0,
        max_offset_samples: 0,
    };
    let mut previous: Option<u64> = None;

    for second in 0..seconds as i64 {
        render_ltc(
            &mut chunk,
            second * sample_rate as i64,
            origin,
            sample_rate,
            rate,
            amplitude,
        );
        for frame in decoder.push(&chunk) {
            result.frames_decoded += 1;
            let Ok(number) = frame.timecode.to_frame_number(rate) else {
                result.frame_errors += 1;
                continue;
            };
            if previous.is_some_and(|p| (p + 1) % day != number) {
                result.frame_errors += 1;
            }
            previous = Some(number);

            let index = (number + day - origin) % day;
            let expected_end = sample_at_frame(index as i64 + 1, sample_rate, rate);
            let offset = (frame.end_sample as i64 - expected_end).abs();
            result.max_offset_samples = result.max_offset_samples.max(offset);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use timecode::FrameRate;

    #[test]
    fn selftest_is_clean() {
        let res = run_selftest(48_000, FrameRate::F2997Df, 10);
        assert_eq!(res.frame_errors, 0);
        assert!(res.frames_decoded >= 297);
        assert!(res.max_offset_samples <= 1);
    }
}
