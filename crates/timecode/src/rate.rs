/// The frame rates this project supports. No others are planned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FrameRate {
    F24,
    F25,
    /// 29.97 fps drop-frame: runs at 30000/1001 fps and skips frame numbers to stay on wall-clock time.
    F2997Df,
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

    /// The rate code MTC and ArtTimeCode share: 0 to 3, slowest first.
    pub fn smpte_code(self) -> u8 {
        match self {
            FrameRate::F24 => 0,
            FrameRate::F25 => 1,
            FrameRate::F2997Df => 2,
            FrameRate::F30 => 3,
        }
    }

    pub fn from_smpte_code(code: u8) -> Option<FrameRate> {
        match code {
            0 => Some(FrameRate::F24),
            1 => Some(FrameRate::F25),
            2 => Some(FrameRate::F2997Df),
            3 => Some(FrameRate::F30),
            _ => None,
        }
    }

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

    #[test]
    fn every_smpte_code_reads_back_as_its_rate_and_no_other_code_is_one() {
        for code in 0..4 {
            let rate = FrameRate::from_smpte_code(code).unwrap();
            assert_eq!(rate.smpte_code(), code);
        }
        let codes: Vec<u8> = FrameRate::ALL.iter().map(|r| r.smpte_code()).collect();
        assert_eq!(codes, [0, 1, 2, 3]);
        assert_eq!(FrameRate::from_smpte_code(4), None);
    }
}
