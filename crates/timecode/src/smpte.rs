//! Timecode values and conversions between frame numbers, timecodes and sample positions.

use std::fmt;

use crate::rate::{FrameRate, DF_FRAMES_PER_10_MIN, DF_FRAMES_PER_DROPPED_MIN};

/// A timecode as shown on a display: hours, minutes, seconds, frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timecode {
    pub hours: u8,
    pub minutes: u8,
    pub seconds: u8,
    pub frames: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimecodeError {
    /// A field is outside its range for the frame rate (hours >= 24, frames >= fps, ...).
    OutOfRange,
    /// The frame number does not exist in drop-frame timecode (frames 00 and 01 of a dropped minute).
    DroppedFrame,
    /// The text is not `HH:MM:SS:FF` (or `HH:MM:SS;FF`).
    Parse,
}

impl fmt::Display for TimecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            TimecodeError::OutOfRange => "timecode field out of range",
            TimecodeError::DroppedFrame => "frame number is skipped in drop-frame timecode",
            TimecodeError::Parse => "expected HH:MM:SS:FF",
        })
    }
}

impl std::error::Error for TimecodeError {}

impl Timecode {
    /// The timecode of frame `n` counted from 00:00:00:00. `n` wraps at 24 hours.
    pub fn from_frame_number(n: u64, rate: FrameRate) -> Timecode {
        let n = n % rate.frames_per_day();
        let fps = rate.nominal_fps() as u64;
        // `display` counts frame numbers as if none were dropped.
        let display = if rate.is_drop_frame() {
            let ten_minute_blocks = n / DF_FRAMES_PER_10_MIN;
            let rest = n % DF_FRAMES_PER_10_MIN;
            // The first minute of each block keeps all 1800 numbers; each later minute drops two.
            let first_minute = fps * 60;
            let dropped_in_block = if rest < first_minute {
                0
            } else {
                2 * (1 + (rest - first_minute) / DF_FRAMES_PER_DROPPED_MIN)
            };
            n + 18 * ten_minute_blocks + dropped_in_block
        } else {
            n
        };
        Timecode {
            hours: (display / (fps * 3_600)) as u8,
            minutes: (display / (fps * 60) % 60) as u8,
            seconds: (display / fps % 60) as u8,
            frames: (display % fps) as u8,
        }
    }

    /// The frame number counted from 00:00:00:00, or an error if this timecode cannot exist at `rate`.
    pub fn to_frame_number(self, rate: FrameRate) -> Result<u64, TimecodeError> {
        let fps = rate.nominal_fps() as u64;
        let (h, m, s, f) = (
            self.hours as u64,
            self.minutes as u64,
            self.seconds as u64,
            self.frames as u64,
        );
        if h >= 24 || m >= 60 || s >= 60 || f >= fps {
            return Err(TimecodeError::OutOfRange);
        }
        let display = ((h * 60 + m) * 60 + s) * fps + f;
        if !rate.is_drop_frame() {
            return Ok(display);
        }
        if s == 0 && f < 2 && m % 10 != 0 {
            return Err(TimecodeError::DroppedFrame);
        }
        let total_minutes = h * 60 + m;
        Ok(display - 2 * (total_minutes - total_minutes / 10))
    }

    /// Parses `HH:MM:SS:FF`; the last separator may be `;` as is conventional for drop-frame.
    pub fn parse(s: &str, rate: FrameRate) -> Result<Timecode, TimecodeError> {
        let mut fields = [0u8; 4];
        let mut parts = s.trim().split([':', ';']);
        for field in &mut fields {
            let part = parts.next().ok_or(TimecodeError::Parse)?;
            if part.is_empty() || part.len() > 2 || !part.bytes().all(|b| b.is_ascii_digit()) {
                return Err(TimecodeError::Parse);
            }
            *field = part.parse().map_err(|_| TimecodeError::Parse)?;
        }
        if parts.next().is_some() {
            return Err(TimecodeError::Parse);
        }
        let tc = Timecode {
            hours: fields[0],
            minutes: fields[1],
            seconds: fields[2],
            frames: fields[3],
        };
        tc.to_frame_number(rate)?;
        Ok(tc)
    }
}

impl fmt::Display for Timecode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:02}:{:02}:{:02}:{:02}",
            self.hours, self.minutes, self.seconds, self.frames
        )
    }
}

/// The frame that contains sample position `sample`, where frame 0 starts at sample 0.
/// Negative positions give negative frames (floor division).
pub fn frame_at_sample(sample: i64, sample_rate: u32, rate: FrameRate) -> i64 {
    let (num, den) = rate.exact();
    (sample as i128 * num as i128).div_euclid(den as i128 * sample_rate as i128) as i64
}

/// The first sample position that belongs to `frame` (the frame boundary rounded up to a whole sample).
pub fn sample_at_frame(frame: i64, sample_rate: u32, rate: FrameRate) -> i64 {
    let (num, den) = rate.exact();
    let scaled = frame as i128 * den as i128 * sample_rate as i128;
    -((-scaled).div_euclid(num as i128)) as i64
}

/// Maps any frame count, including negative ones, onto `0..frames_per_day`.
pub fn wrap_frame(frame: i64, rate: FrameRate) -> u64 {
    frame.rem_euclid(rate.frames_per_day() as i64) as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FrameRate;

    fn tc(h: u8, m: u8, s: u8, f: u8) -> Timecode {
        Timecode {
            hours: h,
            minutes: m,
            seconds: s,
            frames: f,
        }
    }

    #[test]
    fn non_drop_frame_numbers() {
        assert_eq!(
            Timecode::from_frame_number(0, FrameRate::F30),
            tc(0, 0, 0, 0)
        );
        assert_eq!(
            Timecode::from_frame_number(108_000, FrameRate::F30),
            tc(1, 0, 0, 0)
        );
        assert_eq!(
            Timecode::from_frame_number(90_000, FrameRate::F25),
            tc(1, 0, 0, 0)
        );
        assert_eq!(
            Timecode::from_frame_number(86_400, FrameRate::F24),
            tc(1, 0, 0, 0)
        );
    }

    #[test]
    fn drop_frame_numbers() {
        let r = FrameRate::F2997Df;
        assert_eq!(Timecode::from_frame_number(1_799, r), tc(0, 0, 59, 29));
        assert_eq!(Timecode::from_frame_number(1_800, r), tc(0, 1, 0, 2));
        assert_eq!(Timecode::from_frame_number(17_981, r), tc(0, 9, 59, 29));
        assert_eq!(Timecode::from_frame_number(17_982, r), tc(0, 10, 0, 0));
        assert_eq!(Timecode::from_frame_number(107_892, r), tc(1, 0, 0, 0));
    }

    #[test]
    fn round_trips_every_rate() {
        for r in FrameRate::ALL {
            let mut n = 0;
            while n < r.frames_per_day() {
                assert_eq!(Timecode::from_frame_number(n, r).to_frame_number(r), Ok(n));
                n += 997;
            }
        }
    }

    #[test]
    fn wraps_at_24h() {
        for r in FrameRate::ALL {
            assert_eq!(
                Timecode::from_frame_number(r.frames_per_day(), r),
                tc(0, 0, 0, 0)
            );
            assert_eq!(wrap_frame(-1, r), r.frames_per_day() - 1);
        }
    }

    #[test]
    fn rejects_invalid_timecodes() {
        assert_eq!(
            tc(0, 1, 0, 0).to_frame_number(FrameRate::F2997Df),
            Err(TimecodeError::DroppedFrame)
        );
        assert_eq!(
            tc(0, 1, 0, 1).to_frame_number(FrameRate::F2997Df),
            Err(TimecodeError::DroppedFrame)
        );
        assert!(tc(0, 10, 0, 0).to_frame_number(FrameRate::F2997Df).is_ok());
        assert_eq!(
            tc(0, 0, 0, 30).to_frame_number(FrameRate::F30),
            Err(TimecodeError::OutOfRange)
        );
        assert_eq!(
            tc(0, 0, 0, 24).to_frame_number(FrameRate::F24),
            Err(TimecodeError::OutOfRange)
        );
        assert_eq!(
            tc(24, 0, 0, 0).to_frame_number(FrameRate::F25),
            Err(TimecodeError::OutOfRange)
        );
        assert_eq!(
            tc(0, 60, 0, 0).to_frame_number(FrameRate::F25),
            Err(TimecodeError::OutOfRange)
        );
    }

    #[test]
    fn parses_and_displays() {
        assert_eq!(
            Timecode::parse("01:02:03:04", FrameRate::F30),
            Ok(tc(1, 2, 3, 4))
        );
        assert_eq!(
            Timecode::parse("01:02:03;04", FrameRate::F2997Df),
            Ok(tc(1, 2, 3, 4))
        );
        assert_eq!(
            Timecode::parse("1:2:3", FrameRate::F30),
            Err(TimecodeError::Parse)
        );
        assert_eq!(
            Timecode::parse("aa:bb:cc:dd", FrameRate::F30),
            Err(TimecodeError::Parse)
        );
        assert_eq!(
            Timecode::parse("00:01:00:00", FrameRate::F2997Df),
            Err(TimecodeError::DroppedFrame)
        );
        assert_eq!(tc(1, 2, 3, 4).to_string(), "01:02:03:04");
    }

    #[test]
    fn samples_and_frames() {
        assert_eq!(frame_at_sample(48_000, 48_000, FrameRate::F30), 30);
        assert_eq!(frame_at_sample(47_999, 48_000, FrameRate::F30), 29);
        assert_eq!(frame_at_sample(1_601, 48_000, FrameRate::F2997Df), 0);
        assert_eq!(frame_at_sample(1_602, 48_000, FrameRate::F2997Df), 1);
        assert_eq!(frame_at_sample(-1, 48_000, FrameRate::F30), -1);
        assert_eq!(frame_at_sample(-1_600, 48_000, FrameRate::F30), -1);
        assert_eq!(frame_at_sample(-1_601, 48_000, FrameRate::F30), -2);
        assert_eq!(sample_at_frame(30, 48_000, FrameRate::F30), 48_000);
        assert_eq!(sample_at_frame(1, 48_000, FrameRate::F2997Df), 1_602);
        assert_eq!(sample_at_frame(-1, 48_000, FrameRate::F30), -1_600);
    }
}
