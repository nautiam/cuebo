//! Supported frame rates.

/// The frame rates this project supports. No others are planned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FrameRate {
    /// 24 fps (film).
    F24,
    /// 25 fps (EBU).
    F25,
    /// 29.97 fps drop-frame: runs at 30000/1001 fps and skips frame numbers to stay on wall-clock time.
    F2997Df,
    /// 30 fps non-drop.
    F30,
}

impl FrameRate {
    pub const ALL: [FrameRate; 4] = [
        FrameRate::F24,
        FrameRate::F25,
        FrameRate::F2997Df,
        FrameRate::F30,
    ];

    /// Number of frame numbers per second on the timecode display.
    pub fn nominal_fps(self) -> u32 {
        match self {
            FrameRate::F24 => 24,
            FrameRate::F25 => 25,
            FrameRate::F2997Df | FrameRate::F30 => 30,
        }
    }

    pub fn is_drop_frame(self) -> bool {
        matches!(self, FrameRate::F2997Df)
    }

    /// Real frames per second as an exact fraction `(numerator, denominator)`.
    pub fn exact(self) -> (u64, u64) {
        match self {
            FrameRate::F24 => (24, 1),
            FrameRate::F25 => (25, 1),
            FrameRate::F2997Df => (30_000, 1_001),
            FrameRate::F30 => (30, 1),
        }
    }

    /// Number of frames in 24 hours of timecode.
    pub fn frames_per_day(self) -> u64 {
        match self {
            FrameRate::F2997Df => 24 * 6 * DF_FRAMES_PER_10_MIN,
            _ => self.nominal_fps() as u64 * 86_400,
        }
    }
}

/// Frames in ten minutes of 29.97 drop-frame timecode: 10 * 60 * 30 minus 2 dropped in 9 of the 10 minutes.
pub(crate) const DF_FRAMES_PER_10_MIN: u64 = 17_982;
/// Frames in a drop-frame minute that drops two frame numbers.
pub(crate) const DF_FRAMES_PER_DROPPED_MIN: u64 = 1_798;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_per_day_values() {
        assert_eq!(FrameRate::F24.frames_per_day(), 2_073_600);
        assert_eq!(FrameRate::F25.frames_per_day(), 2_160_000);
        assert_eq!(FrameRate::F2997Df.frames_per_day(), 2_589_408);
        assert_eq!(FrameRate::F30.frames_per_day(), 2_592_000);
    }
}
