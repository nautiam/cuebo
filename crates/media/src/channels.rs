/// Which channels of a file make the music, once its LTC channels are left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicLayout {
    Stereo(u16, u16),
    /// On both sides.
    Mono(u16),
    Silent,
}

/// The music is channels 0 and 1 (0 alone in a mono file) less those in `ltc`; channels the
/// file does not have are ignored, as after a relink to a file with fewer channels.
pub fn music_channels(channels: u16, ltc: &[u16]) -> MusicLayout {
    let mut music = (0..channels.min(2)).filter(|channel| !ltc.contains(channel));
    match (music.next(), music.next()) {
        (Some(left), Some(right)) => MusicLayout::Stereo(left, right),
        (Some(only), None) => MusicLayout::Mono(only),
        _ => MusicLayout::Silent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_channels_drops_the_ltc_channel() {
        use MusicLayout::*;
        let cases: [(u16, &[u16], MusicLayout); 7] = [
            (2, &[], Stereo(0, 1)),
            (1, &[], Mono(0)),
            (2, &[1], Mono(0)),
            (2, &[0], Mono(1)),
            (2, &[0, 1], Silent),
            (1, &[0], Silent),
            (4, &[2], Stereo(0, 1)),
        ];
        for (channels, ltc, expected) in cases {
            assert_eq!(
                music_channels(channels, ltc),
                expected,
                "{channels} {ltc:?}"
            );
        }
        assert_eq!(music_channels(2, &[5]), Stereo(0, 1));
        assert_eq!(music_channels(1, &[1]), Mono(0));
    }
}
