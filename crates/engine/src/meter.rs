//! The peak of each output channel: noted by the audio thread, taken by the control side.

use std::sync::atomic::{AtomicU32, Ordering};

pub struct Meter {
    /// `f32` bits: for values of zero or more, the bits order as the numbers do.
    peaks: Box<[AtomicU32]>,
}

impl Meter {
    pub fn new(channels: usize) -> Meter {
        Meter {
            peaks: (0..channels).map(|_| AtomicU32::new(0)).collect(),
        }
    }

    pub fn channels(&self) -> usize {
        self.peaks.len()
    }

    /// No lock, no allocation. `peak` is an absolute value; NaN and anything not above zero are
    /// left out. Infinity is kept as `f32::MAX`: JSON cannot carry it, and it must still clip.
    pub fn note(&self, channel: usize, peak: f32) {
        if let Some(slot) = self.peaks.get(channel) {
            if peak > 0.0 {
                slot.fetch_max(peak.min(f32::MAX).to_bits(), Ordering::Relaxed);
            }
        }
    }

    /// One atomic write per channel for a whole interleaved block.
    pub fn note_block(&self, out: &[f32], channels: usize) {
        if channels == 0 {
            return;
        }
        for channel in 0..channels.min(self.peaks.len()) {
            let peak = out
                .iter()
                .skip(channel)
                .step_by(channels)
                .fold(0.0f32, |peak, value| peak.max(value.abs()));
            self.note(channel, peak);
        }
    }

    /// The highest peak of each channel since the last call; 0 where nothing sounded.
    pub fn take(&self) -> Vec<f32> {
        self.peaks
            .iter()
            .map(|peak| f32::from_bits(peak.swap(0, Ordering::Relaxed)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_gives_the_highest_peak_since_the_last_take() {
        let meter = Meter::new(2);
        meter.note(0, 0.25);
        meter.note(0, 0.75);
        meter.note(0, 0.5);
        meter.note(1, 0.125);
        assert_eq!(meter.take(), vec![0.75, 0.125]);
        assert_eq!(meter.take(), vec![0.0, 0.0]);
        meter.note(1, 0.0625);
        assert_eq!(meter.take(), vec![0.0, 0.0625]);
    }

    #[test]
    fn nan_below_zero_and_unknown_channels_are_left_out() {
        let meter = Meter::new(1);
        meter.note(0, 0.5);
        meter.note(0, f32::NAN);
        meter.note(0, -1.0);
        meter.note(3, 1.0);
        assert_eq!(meter.take(), vec![0.5]);
    }

    #[test]
    fn infinity_reads_as_the_largest_finite_peak() {
        let meter = Meter::new(3);
        meter.note(0, f32::INFINITY);
        meter.note_block(&[0.5, f32::NEG_INFINITY, f32::NAN, 0.25, 0.5, 0.75], 3);
        assert_eq!(meter.take(), vec![f32::MAX, f32::MAX, 0.75]);
    }

    #[test]
    fn a_block_is_noted_by_channel_whatever_the_sign() {
        let meter = Meter::new(3);
        meter.note_block(&[0.1, -0.9, 0.0, -0.4, 0.2, 0.0], 3);
        assert_eq!(meter.take(), vec![0.4, 0.9, 0.0]);
    }

    #[test]
    fn a_meter_shorter_than_the_block_keeps_its_own_channels() {
        let meter = Meter::new(1);
        meter.note_block(&[0.3, 0.8, 0.5, 0.6], 2);
        assert_eq!(meter.take(), vec![0.5]);
        assert_eq!(meter.channels(), 1);
    }
}
