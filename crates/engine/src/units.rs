//! A position in the samples of a track's file and the same position in the engine's samples.

/// Rounds up, so a frame edge in the track never lands before that edge in the engine.
pub fn to_engine(track_samples: i64, track_rate: u32, engine_rate: u32) -> i64 {
    let scaled = i128::from(track_samples) * i128::from(engine_rate);
    -(-scaled).div_euclid(i128::from(track_rate)) as i64
}

/// Rounds down: the track sample at or before the engine sample.
pub fn to_track(engine_samples: i64, track_rate: u32, engine_rate: u32) -> i64 {
    let scaled = i128::from(engine_samples) * i128::from(track_rate);
    scaled.div_euclid(i128::from(engine_rate)) as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use timecode::{frame_at_sample, sample_at_frame, FrameRate};

    #[test]
    fn same_rate_is_identity() {
        for n in [-48_001, -1, 0, 1, 47_999, 1 << 40] {
            assert_eq!(to_engine(n, 48_000, 48_000), n);
            assert_eq!(to_track(n, 48_000, 48_000), n);
        }
    }

    #[test]
    fn a_frame_edge_never_lands_before_the_edge() {
        for rate in FrameRate::ALL {
            for (tr, er) in [(44_100, 48_000), (48_000, 44_100), (96_000, 48_000)] {
                for frame in 0..=2000 {
                    let s = sample_at_frame(frame, tr, rate);
                    let e = to_engine(s, tr, er);
                    assert_eq!(
                        frame_at_sample(e, er, rate),
                        frame,
                        "{rate:?} {tr} {er} {frame}"
                    );
                    let back = to_track(e, tr, er);
                    assert!(back >= s && back - s <= 1, "{rate:?} {tr} {er} {frame}");
                }
            }
        }
    }

    #[test]
    fn negative_positions_round_the_same_way() {
        assert_eq!(to_engine(-44_100, 44_100, 48_000), -48_000);
        assert_eq!(to_engine(-1, 44_100, 48_000), -1);
        assert_eq!(to_track(-1, 44_100, 48_000), -1);
    }
}
