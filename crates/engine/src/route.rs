//! What each output channel of the device carries.

/// Routes past this many channels are muted.
pub const MAX_CHANNELS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelSource {
    Mute,
    Left,
    Right,
    Mono,
    Ltc,
}

/// One channel: the music in mono. Two or more: left and right on the first two, the rest muted.
pub fn default_routing(channels: usize) -> Vec<ChannelSource> {
    match channels {
        0 => Vec::new(),
        1 => vec![ChannelSource::Mono],
        _ => {
            let mut routes = vec![ChannelSource::Mute; channels];
            routes[0] = ChannelSource::Left;
            routes[1] = ChannelSource::Right;
            routes
        }
    }
}

/// Interleaves one block onto the device's channels; allocation-free.
pub(crate) fn mix(
    out: &mut [f32],
    routes: &[ChannelSource; MAX_CHANNELS],
    left: &[f32],
    right: &[f32],
    ltc: &[f32],
) {
    let channels = out.len() / left.len().max(1);
    for (frame, slots) in out.chunks_exact_mut(channels.max(1)).enumerate() {
        for (channel, slot) in slots.iter_mut().enumerate() {
            *slot = match routes.get(channel).copied().unwrap_or(ChannelSource::Mute) {
                ChannelSource::Mute => 0.0,
                ChannelSource::Left => left[frame],
                ChannelSource::Right => right[frame],
                ChannelSource::Mono => (left[frame] + right[frame]) / 2.0,
                ChannelSource::Ltc => ltc[frame],
            };
        }
    }
}
