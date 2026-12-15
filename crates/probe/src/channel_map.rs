//! Which signal goes to which output channel.

/// What one output channel carries. These are the five choices the design gives each channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelSource {
    Mute,
    Left,
    Right,
    Mono,
    Ltc,
}

impl ChannelSource {
    pub fn name(self) -> &'static str {
        match self {
            ChannelSource::Mute => "MUTE",
            ChannelSource::Left => "L",
            ChannelSource::Right => "R",
            ChannelSource::Mono => "MONO",
            ChannelSource::Ltc => "LTC",
        }
    }
}

/// Parses a comma-separated map such as `L,R,LTC` or `mono, ltc`. Channel 1 comes first.
pub fn parse_channel_map(s: &str) -> Result<Vec<ChannelSource>, String> {
    if s.trim().is_empty() {
        return Err("channel map is empty; expected e.g. L,R,LTC".to_string());
    }
    s.split(',')
        .map(|item| match item.trim().to_ascii_uppercase().as_str() {
            "MUTE" => Ok(ChannelSource::Mute),
            "L" => Ok(ChannelSource::Left),
            "R" => Ok(ChannelSource::Right),
            "MONO" => Ok(ChannelSource::Mono),
            "LTC" => Ok(ChannelSource::Ltc),
            other => Err(format!(
                "unknown channel source '{other}'; use MUTE, L, R, MONO or LTC"
            )),
        })
        .collect()
}

/// Pads the map with `Mute` up to the device's channel count, or fails if the map is longer.
pub fn fit_channel_map(
    map: &[ChannelSource],
    device_channels: usize,
) -> Result<Vec<ChannelSource>, String> {
    if map.len() > device_channels {
        return Err(format!(
            "channel map has {} entries but the device only has {} output channels",
            map.len(),
            device_channels
        ));
    }
    let mut fitted = map.to_vec();
    fitted.resize(device_channels, ChannelSource::Mute);
    Ok(fitted)
}

/// Writes `left.len()` frames into `out`, interleaved, one channel per map entry.
/// Allocation-free: called from the audio callback.
pub fn mix_interleaved(
    out: &mut [f32],
    map: &[ChannelSource],
    left: &[f32],
    right: &[f32],
    ltc: &[f32],
) {
    debug_assert_eq!(out.len(), left.len() * map.len());
    for (frame, chunk) in out.chunks_exact_mut(map.len()).enumerate() {
        for (slot, source) in chunk.iter_mut().zip(map) {
            *slot = match source {
                ChannelSource::Mute => 0.0,
                ChannelSource::Left => left[frame],
                ChannelSource::Right => right[frame],
                ChannelSource::Mono => (left[frame] + right[frame]) / 2.0,
                ChannelSource::Ltc => ltc[frame],
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_maps() {
        use ChannelSource::*;
        assert_eq!(parse_channel_map("L,R,LTC"), Ok(vec![Left, Right, Ltc]));
        assert_eq!(parse_channel_map("mono, ltc"), Ok(vec![Mono, Ltc]));
        assert_eq!(
            parse_channel_map("MUTE,MUTE,L,R"),
            Ok(vec![Mute, Mute, Left, Right])
        );
        assert!(parse_channel_map("L,X").is_err());
        assert!(parse_channel_map("").is_err());
    }

    #[test]
    fn fits_map_to_device() {
        use ChannelSource::*;
        assert_eq!(
            fit_channel_map(&[Mono, Ltc], 4),
            Ok(vec![Mono, Ltc, Mute, Mute])
        );
        assert_eq!(fit_channel_map(&[Left, Right], 2), Ok(vec![Left, Right]));
        let err = fit_channel_map(&[Left, Right, Ltc], 2).unwrap_err();
        assert!(err.contains('3') && err.contains('2'));
    }

    #[test]
    fn mixes_two_channel_laptop_case() {
        use ChannelSource::*;
        let mut out = [9.0f32; 4];
        mix_interleaved(
            &mut out,
            &[Mono, Ltc],
            &[0.25, 0.5],
            &[0.75, 0.0],
            &[0.125, -0.125],
        );
        assert_eq!(out, [0.5, 0.125, 0.25, -0.125]);
    }

    #[test]
    fn mixes_multichannel_with_mute() {
        use ChannelSource::*;
        let mut out = [9.0f32; 4];
        mix_interleaved(
            &mut out,
            &[Left, Right, Ltc, Mute],
            &[0.25],
            &[0.75],
            &[0.125],
        );
        assert_eq!(out, [0.25, 0.75, 0.125, 0.0]);
    }
}
