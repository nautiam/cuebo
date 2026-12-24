//! Art-Net timecode: one packet a frame while playing, one at every break.

#[cfg(test)]
use std::net::SocketAddr;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::Instant;

use timecode::artnet::artnet_timecode_packet;
use timecode::{frame_at_sample, sample_at_frame, wrap_frame, FrameRate, Timecode};

use super::net::InterfaceInfo;
use super::own::{self, OwnSocket};
use super::sender::{Schedule, TimecodeSender, Timecoded};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArtnetTarget {
    Broadcast,
    Unicast(Ipv4Addr),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtnetConfig {
    pub enabled: bool,
    /// By name; `None` lets the system choose.
    pub interface: Option<String>,
    pub target: ArtnetTarget,
    pub offset_frames: i32,
}

pub trait PacketSink: Send {
    fn send(&mut self, packet: &[u8; 19]) -> Result<(), String>;
}

/// Which packet goes out at which engine sample, for one track.
#[derive(Clone)]
pub struct ArtnetSchedule {
    rate: FrameRate,
    engine_rate: u32,
    /// Timecode frame at engine sample 0, with the output's offset added.
    origin: i64,
    next: i64,
}

impl ArtnetSchedule {
    pub fn new(rate: FrameRate, engine_rate: u32, origin_frame: u64, offset_frames: i32) -> Self {
        ArtnetSchedule {
            rate,
            engine_rate,
            origin: (origin_frame % rate.frames_per_day()) as i64 + i64::from(offset_frames),
            next: 0,
        }
    }

    /// The packet for the frame `position` is in; the next one is the following frame.
    pub fn locate(&mut self, position: i64) -> [u8; 19] {
        let frame = frame_at_sample(position, self.engine_rate, self.rate);
        self.next = frame + 1;
        self.packet(frame)
    }

    // Never runs out, so not an `Iterator`: the name is the plan's.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> (i64, [u8; 19]) {
        let frame = self.next;
        self.next += 1;
        (
            sample_at_frame(frame, self.engine_rate, self.rate),
            self.packet(frame),
        )
    }

    fn packet(&self, frame: i64) -> [u8; 19] {
        let tc = Timecode::from_frame_number(wrap_frame(self.origin + frame, self.rate), self.rate);
        artnet_timecode_packet(tc, self.rate, 0)
    }
}

impl Schedule for ArtnetSchedule {
    type Packet = [u8; 19];

    type Track = Timecoded;

    fn for_track(&(rate, origin_frame): &Timecoded, engine_rate: u32, offset_frames: i32) -> Self {
        ArtnetSchedule::new(rate, engine_rate, origin_frame, offset_frames)
    }

    fn locate_packet(&mut self, position: i64, began: i64, _from: Option<i64>) -> Option<[u8; 19]> {
        Some(self.locate(position.max(began)))
    }

    fn next_packet(&mut self, end: Option<i64>) -> Option<(i64, [u8; 19])> {
        Some(self.clone().next()).filter(|(position, _)| end.is_none_or(|end| *position < end))
    }

    fn sent(&mut self) {
        self.next += 1;
    }
}

/// The address to bind and the address to send to.
pub(crate) fn destination(
    config: &ArtnetConfig,
    interfaces: &[InterfaceInfo],
    port: u16,
) -> Result<(Ipv4Addr, SocketAddrV4), String> {
    let chosen = match &config.interface {
        None => None,
        Some(name) => Some(
            interfaces
                .iter()
                .find(|interface| &interface.name == name)
                .ok_or_else(|| format!("the network interface {name} is not there"))?,
        ),
    };
    let bind = chosen.map_or(Ipv4Addr::UNSPECIFIED, |interface| interface.address);
    let to = match config.target {
        ArtnetTarget::Broadcast => {
            chosen.map_or(Ipv4Addr::BROADCAST, |interface| interface.broadcast)
        }
        ArtnetTarget::Unicast(address) => address,
    };
    Ok((bind, SocketAddrV4::new(to, port)))
}

#[cfg(test)]
pub(crate) fn own_senders() -> Vec<SocketAddr> {
    own::ARTNET.addresses()
}

pub(crate) struct Udp {
    socket: UdpSocket,
    to: SocketAddrV4,
    _own: OwnSocket,
}

impl Udp {
    #[cfg(test)]
    pub(crate) fn socket_address(&self) -> SocketAddr {
        self.socket.local_addr().unwrap()
    }
}

impl PacketSink for Udp {
    fn send(&mut self, packet: &[u8; 19]) -> Result<(), String> {
        self.socket
            .send_to(packet, self.to)
            .map(drop)
            .map_err(|error| error.to_string())
    }
}

/// `None` when Art-Net is off: then no socket is opened.
pub(crate) fn connect(
    config: &ArtnetConfig,
    interfaces: &[InterfaceInfo],
    port: u16,
    epoch: Instant,
) -> Result<Option<TimecodeSender>, String> {
    if !config.enabled {
        return Ok(None);
    }
    let sink = udp(config, interfaces, port)?;
    start_sender(Box::new(sink), epoch)
        .map(Some)
        .map_err(|error| error.to_string())
}

pub(crate) fn udp(
    config: &ArtnetConfig,
    interfaces: &[InterfaceInfo],
    port: u16,
) -> Result<Udp, String> {
    let (bind, to) = destination(config, interfaces, port)?;
    let socket = UdpSocket::bind((bind, 0)).map_err(|error| error.to_string())?;
    if config.target == ArtnetTarget::Broadcast {
        socket
            .set_broadcast(true)
            .map_err(|error| error.to_string())?;
    }
    let own = own::ARTNET.register(&socket);
    Ok(Udp {
        socket,
        to,
        _own: own,
    })
}

pub(crate) fn start_sender(
    mut sink: Box<dyn PacketSink>,
    epoch: Instant,
) -> std::io::Result<TimecodeSender> {
    let send = Box::new(move |packet: &[u8; 19]| sink.send(packet));
    TimecodeSender::start::<ArtnetSchedule>("cuebo-artnet", send, epoch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outputs::sender::Feed;
    use crate::outputs::stalls::waited_to_run;
    use crate::timemap::{Anchor, TimeMap};
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use timecode::artnet::ARTNET_PORT;

    const SR: u32 = 48_000;

    fn frame(tc: &str, rate: FrameRate) -> u64 {
        Timecode::parse(tc, rate)
            .unwrap()
            .to_frame_number(rate)
            .unwrap()
    }

    fn packet(frame: i64, rate: FrameRate) -> [u8; 19] {
        let tc = Timecode::from_frame_number(wrap_frame(frame, rate), rate);
        artnet_timecode_packet(tc, rate, 0)
    }

    fn timecode_of(packet: &[u8]) -> (u8, u8, u8, u8) {
        (packet[17], packet[16], packet[15], packet[14])
    }

    #[test]
    fn one_packet_per_frame_with_the_frame_timecode() {
        for rate in FrameRate::ALL {
            let origin = frame("01:00:00:00", rate) as i64;
            let mut schedule = ArtnetSchedule::new(rate, SR, origin as u64, 0);
            assert_eq!(schedule.locate(0), packet(origin, rate), "{rate:?}");
            for i in 1.. {
                let (position, sent) = schedule.next();
                if position > 3 * i64::from(SR) {
                    break;
                }
                assert_eq!(position, sample_at_frame(i, SR, rate), "{rate:?} {i}");
                assert_eq!(sent, packet(origin + i, rate), "{rate:?} {i}");
            }
        }
    }

    #[test]
    fn locate_reports_the_position_once() {
        let rate = FrameRate::F25;
        let origin = frame("10:00:00:00", rate) as i64;
        for at in [
            sample_at_frame(40, SR, rate),
            sample_at_frame(40, SR, rate) + 123,
        ] {
            let mut schedule = ArtnetSchedule::new(rate, SR, origin as u64, 0);
            assert_eq!(schedule.locate(at), packet(origin + 40, rate));
            assert_eq!(
                schedule.next(),
                (sample_at_frame(41, SR, rate), packet(origin + 41, rate))
            );
        }
    }

    #[test]
    fn offset_frames_shift_and_wrap() {
        let rate = FrameRate::F30;
        let mut schedule = ArtnetSchedule::new(rate, SR, frame("23:59:59:29", rate), 2);
        assert_eq!(schedule.locate(0), packet(1, rate));
        let mut schedule = ArtnetSchedule::new(rate, SR, 0, -1);
        assert_eq!(
            schedule.locate(0),
            packet(frame("23:59:59:29", rate) as i64, rate)
        );
    }

    #[test]
    fn pre_roll_counts_up_like_ltc() {
        let rate = FrameRate::F2997Df;
        let origin = frame("01:00:00:00", rate) as i64;
        let mut schedule = ArtnetSchedule::new(rate, SR, origin as u64, 0);
        let start = -2 * i64::from(SR) + 123;
        let first = frame_at_sample(start, SR, rate);
        assert_eq!(schedule.locate(start), packet(origin + first, rate));
        let mut position = start;
        for i in 1..=90 {
            let (at, sent) = schedule.next();
            assert!(at > position);
            position = at;
            assert_eq!(sent, packet(origin + first + i, rate));
            assert_eq!(frame_at_sample(at, SR, rate), first + i);
        }
        assert!(position > 0, "the count reached the music");
    }

    fn en0() -> Vec<InterfaceInfo> {
        vec![InterfaceInfo {
            name: "en0".into(),
            address: Ipv4Addr::new(192, 168, 1, 10),
            broadcast: Ipv4Addr::new(192, 168, 1, 255),
        }]
    }

    fn config(interface: Option<&str>, target: ArtnetTarget) -> ArtnetConfig {
        ArtnetConfig {
            enabled: true,
            interface: interface.map(str::to_string),
            target,
            offset_frames: 0,
        }
    }

    #[test]
    fn broadcast_uses_the_interface_broadcast_address() {
        let chosen = config(Some("en0"), ArtnetTarget::Broadcast);
        assert_eq!(
            destination(&chosen, &en0(), ARTNET_PORT),
            Ok((
                Ipv4Addr::new(192, 168, 1, 10),
                SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 255), 6454)
            ))
        );
    }

    #[test]
    fn broadcast_without_an_interface_is_limited_broadcast() {
        let any = config(None, ArtnetTarget::Broadcast);
        assert_eq!(
            destination(&any, &en0(), ARTNET_PORT),
            Ok((
                Ipv4Addr::UNSPECIFIED,
                SocketAddrV4::new(Ipv4Addr::BROADCAST, 6454)
            ))
        );
    }

    #[test]
    fn unicast_goes_to_the_address() {
        let to = Ipv4Addr::new(10, 0, 0, 5);
        assert_eq!(
            destination(
                &config(None, ArtnetTarget::Unicast(to)),
                &en0(),
                ARTNET_PORT
            ),
            Ok((Ipv4Addr::UNSPECIFIED, SocketAddrV4::new(to, 6454)))
        );
        assert_eq!(
            destination(
                &config(Some("en0"), ArtnetTarget::Unicast(to)),
                &en0(),
                ARTNET_PORT
            ),
            Ok((Ipv4Addr::new(192, 168, 1, 10), SocketAddrV4::new(to, 6454)))
        );
    }

    #[test]
    fn a_vanished_interface_is_an_error() {
        for target in [
            ArtnetTarget::Broadcast,
            ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST),
        ] {
            assert!(destination(&config(Some("eth9"), target), &en0(), ARTNET_PORT).is_err());
            let gone = connect(&config(Some("eth9"), target), &en0(), 1, Instant::now());
            assert!(gone.is_err());
        }
    }

    fn feed(map: &Arc<TimeMap>) -> Feed {
        Feed {
            map: map.clone(),
            engine_rate: SR,
            track: Some((FrameRate::F30, 0)),
            offset_frames: 0,
            loads: 0,
            loaded: 0,
            next: None,
            runs_on: false,
        }
    }

    fn nanos(epoch: Instant) -> u64 {
        epoch.elapsed().as_nanos() as u64
    }

    fn listener() -> (UdpSocket, u16) {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let port = socket.local_addr().unwrap().port();
        (socket, port)
    }

    fn received(socket: &UdpSocket) -> Vec<Vec<u8>> {
        let mut packets = Vec::new();
        let mut buffer = [0u8; 64];
        while let Ok(length) = socket.recv(&mut buffer) {
            packets.push(buffer[..length].to_vec());
        }
        packets
    }

    #[test]
    fn packets_arrive_over_loopback() {
        let (socket, port) = listener();
        let epoch = Instant::now();
        let map = Arc::new(TimeMap::default());
        let unicast = config(None, ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST));
        let sender = connect(&unicast, &[], port, epoch).unwrap().unwrap();
        sender.feed(feed(&map));
        let began = nanos(epoch) + 20_000_000;
        for k in 0..100u64 {
            map.publish(Anchor {
                position: 480 * k as i64,
                at_nanos: began + k * 10_000_000,
                playing: true,
                generation: 1,
                loads: 0,
            });
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(sender);
        // A slow runner stretches the sleeps; the sender keeps 30 fps of real time.
        let elapsed = nanos(epoch).saturating_sub(began) as f64 / 1e9;
        let expected = (elapsed * 30.0).round() as usize;
        let packets = received(&socket);
        assert!(
            packets.len().abs_diff(expected) <= 2,
            "{} packets in {elapsed:.3} s, expected {expected}",
            packets.len()
        );
        let rate = FrameRate::F30;
        for (i, sent) in packets.iter().enumerate() {
            assert_eq!(&sent[..8], b"Art-Net\0");
            assert_eq!(
                timecode_of(sent),
                timecode_of(&packet(i as i64, rate)),
                "packet {i}"
            );
        }
    }

    #[test]
    fn disabled_sends_nothing() {
        let (socket, port) = listener();
        let off = ArtnetConfig {
            enabled: false,
            ..config(None, ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST))
        };
        let sender = connect(&off, &[], port, Instant::now()).unwrap();
        assert!(sender.is_none());
        std::thread::sleep(Duration::from_millis(300));
        assert!(received(&socket).is_empty());
    }

    type Sent = Arc<Mutex<Vec<(Instant, [u8; 19])>>>;

    struct Recorder(Sent);

    impl PacketSink for Recorder {
        fn send(&mut self, packet: &[u8; 19]) -> Result<(), String> {
            self.0.lock().unwrap().push((Instant::now(), *packet));
            Ok(())
        }
    }

    /// Fails its first sends, as a socket does while its network is briefly gone.
    struct Blip {
        failures: u32,
        sent: Sent,
    }

    impl PacketSink for Blip {
        fn send(&mut self, packet: &[u8; 19]) -> Result<(), String> {
            if self.failures > 0 {
                self.failures -= 1;
                return Err("network is unreachable".into());
            }
            self.sent.lock().unwrap().push((Instant::now(), *packet));
            Ok(())
        }
    }

    #[test]
    fn packets_go_out_again_once_the_network_is_back() {
        let epoch = Instant::now();
        let map = Arc::new(TimeMap::default());
        let sent: Sent = Arc::default();
        let blip = Blip {
            failures: 5,
            sent: sent.clone(),
        };
        let sender = start_sender(Box::new(blip), epoch).unwrap();
        sender.feed(feed(&map));
        for k in 0..50u64 {
            map.publish(Anchor {
                position: 480 * k as i64,
                at_nanos: nanos(epoch),
                playing: true,
                generation: 1,
                loads: 0,
            });
            std::thread::sleep(Duration::from_millis(10));
        }
        let failed = sender.failed();
        drop(sender);
        assert!(
            sent.lock().unwrap().len() > 5,
            "{} packets after the blip",
            sent.lock().unwrap().len()
        );
        assert_eq!(failed, None);
    }

    #[test]
    fn pause_sends_one_last_packet() {
        let epoch = Instant::now();
        let map = Arc::new(TimeMap::default());
        let sent: Sent = Arc::default();
        let sender = start_sender(Box::new(Recorder(sent.clone())), epoch).unwrap();
        sender.feed(feed(&map));
        for k in 0..30u64 {
            map.publish(Anchor {
                position: 480 * k as i64,
                at_nanos: nanos(epoch),
                playing: true,
                generation: 1,
                loads: 0,
            });
            std::thread::sleep(Duration::from_millis(10));
        }
        // Far from where playing got to, so a late playing packet cannot pass for the pause.
        let paused_at = 48_000 * 10 + 17;
        let paused = Instant::now();
        for _ in 0..30 {
            map.publish(Anchor {
                position: paused_at,
                at_nanos: nanos(epoch),
                playing: false,
                generation: 2,
                loads: 0,
            });
            std::thread::sleep(Duration::from_millis(10));
        }
        let stopped = Instant::now();
        drop(sender);
        let sent = sent.lock().unwrap();
        let rate = FrameRate::F30;
        let last = packet(frame_at_sample(paused_at, SR, rate), rate);
        assert!(sent.len() > 5, "{} packets while playing", sent.len());
        assert_eq!(sent.last().unwrap().1, last);
        let after: Vec<&[u8; 19]> = sent
            .iter()
            .filter(|(at, _)| *at >= paused)
            .map(|(_, sent)| sent)
            .collect();
        assert_eq!(after.iter().filter(|sent| ***sent == last).count(), 1);
        // Sent while the pause was still being published, however late a slow machine runs it.
        assert!(
            sent.iter().all(|(at, _)| *at < stopped),
            "sent after the pause"
        );
    }

    #[test]
    fn a_new_map_whose_first_anchor_was_heard_does_not_step_back() {
        // A device found again: the new core's map comes with its first anchor already heard.
        let epoch = Instant::now();
        let sent: Sent = Arc::default();
        let sender = start_sender(Box::new(Recorder(sent.clone())), epoch).unwrap();
        let began = nanos(epoch);
        let on_line = |at_nanos: u64| Anchor {
            position: ((at_nanos - began) * 48 / 1_000_000) as i64,
            at_nanos,
            playing: true,
            generation: 1,
            loads: 0,
        };
        let old = Arc::new(TimeMap::default());
        sender.feed(feed(&old));
        for _ in 0..30 {
            old.publish(on_line(nanos(epoch)));
            std::thread::sleep(Duration::from_millis(10));
        }
        let new = Arc::new(TimeMap::default());
        new.publish(on_line(nanos(epoch) - 60_000_000));
        let before = sent.lock().unwrap().len();
        sender.feed(feed(&new));
        std::thread::sleep(Duration::from_millis(30));
        for _ in 0..10 {
            new.publish(on_line(nanos(epoch)));
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(sender);
        let frames: Vec<u32> = (sent.lock().unwrap().iter())
            .map(|(_, packet)| {
                let (h, m, s, f) = timecode_of(packet);
                ((u32::from(h) * 60 + u32::from(m)) * 60 + u32::from(s)) * 30 + u32::from(f)
            })
            .collect();
        assert!(frames.len() > before + 1, "{frames:?}");
        // Once again at the join is a repeat; one before it is the frame stepping back.
        assert!(frames.windows(2).all(|two| two[1] >= two[0]), "{frames:?}");
    }

    #[test]
    fn a_switch_read_late_still_starts_at_the_first_frame_of_the_next_track() {
        // The next track starts on its first anchor itself, which the sender reads 65 ms late.
        let epoch = Instant::now();
        let map = Arc::new(TimeMap::default());
        let sent: Sent = Arc::default();
        let sender = start_sender(Box::new(Recorder(sent.clone())), epoch).unwrap();
        let rate = FrameRate::F25;
        sender.feed(Feed {
            track: Some((rate, frame("01:00:00:00", rate))),
            loads: 1,
            next: Some(((rate, frame("02:00:00:00", rate)), 2, 0)),
            runs_on: false,
            ..feed(&map)
        });
        let began = nanos(epoch);
        let mut last = began;
        for _ in 0..20 {
            last = nanos(epoch);
            map.publish(Anchor {
                position: ((last - began) * 48 / 1_000_000) as i64,
                at_nanos: last,
                playing: true,
                generation: 1,
                loads: 1,
            });
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(60));
        map.publish(Anchor {
            position: 0,
            at_nanos: last + 5_000_000,
            playing: true,
            generation: 2,
            loads: 2,
        });
        std::thread::sleep(Duration::from_millis(100));
        drop(sender);
        let sent = sent.lock().unwrap();
        let b = (sent.iter())
            .position(|(_, packet)| packet[17] == 2)
            .expect("a packet of the next track");
        assert_eq!(timecode_of(&sent[b].1), (2, 0, 0, 0));
    }

    #[test]
    fn a_next_track_first_seen_well_into_it_still_starts_at_its_first_frame() {
        let epoch = Instant::now();
        let map = Arc::new(TimeMap::default());
        let sent: Sent = Arc::default();
        let sender = start_sender(Box::new(Recorder(sent.clone())), epoch).unwrap();
        let rate = FrameRate::F30;
        sender.feed(Feed {
            track: Some((rate, frame("01:00:00:00", rate))),
            loads: 1,
            next: Some(((rate, frame("02:00:00:00", rate)), 2, 0)),
            ..feed(&map)
        });
        let first_of = |hour: u8| {
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                let first = (sent.lock().unwrap().iter())
                    .map(|(_, packet)| timecode_of(packet))
                    .find(|timecode| timecode.0 == hour);
                if first.is_some() || Instant::now() > until {
                    return first;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let publish = |loads: u64, began: u64, at_nanos: u64| {
            map.publish(Anchor {
                position: ((at_nanos - began) * 48 / 1_000_000) as i64,
                at_nanos,
                playing: true,
                generation: loads,
                loads,
            });
        };
        let a = nanos(epoch);
        publish(1, a, a);
        assert!(first_of(1).is_some(), "no packet of the first track");
        std::thread::sleep(Duration::from_millis(60));
        // Told at once and already heard, as after a late callback: the last is in frame 1.
        let b = nanos(epoch) - 45_000_000;
        for block in 0..=4 {
            publish(2, b, b + block * 10_000_000);
        }
        assert_eq!(first_of(2), Some((2, 0, 0, 0)));
        drop(sender);
    }

    struct BeforeAJump {
        sent: Vec<(Instant, [u8; 19])>,
        /// When the jump back is heard, and when the sleep made late began and woke.
        jump: Instant,
        late: Option<(Instant, Instant)>,
        /// The most any sleep near the jump woke past its end, the one made late included, or the
        /// sender waited to run there.
        stalled: Duration,
    }

    impl BeforeAJump {
        /// The sleep made late was frame 37's, and woke on the side of the jump asked for: a
        /// Mac's sleeps wake late on their own, so one before may already have passed it.
        fn as_asked(&self, before_the_jump: bool) -> bool {
            let Some((asleep, woke)) = self.late else {
                return false;
            };
            let last = self.sent.iter().rev().find(|(at, _)| *at < asleep);
            last.is_some_and(|(_, sent)| *sent == packet(36, FrameRate::F25))
                && (woke < self.jump) == before_the_jump
        }

        /// Each frame sent near the jump, with when in ms from it.
        fn frames(&self) -> Vec<(u32, i64)> {
            (self.sent.iter())
                .map(|(at, packet)| {
                    let (_, _, s, f) = timecode_of(packet);
                    let ms = if *at >= self.jump {
                        (*at - self.jump).as_millis() as i64
                    } else {
                        -((self.jump - *at).as_millis() as i64)
                    };
                    (u32::from(s) * 25 + u32::from(f), ms)
                })
                .filter(|(_, ms)| (-200..200).contains(ms))
                .collect()
        }
    }

    /// Plays a loop to B at 1.5 s, frame 37 the last before it; the first sleep to end from
    /// frame 37 on wakes at `wake` ms after the jump instead. `device_stalls`: the device renders
    /// up to 1.47 s, then nothing until the jump has been heard.
    fn wake_late_before_a_jump(wake: i64, device_stalls: bool) -> BeforeAJump {
        let epoch = Instant::now();
        let map = Arc::new(TimeMap::default());
        let sent: Sent = Arc::default();
        let mut sink = Recorder(sent.clone());
        let send = Box::new(move |packet: &[u8; 19]| sink.send(packet));
        let began = nanos(epoch) + 100_000_000;
        let jump = began + 1_500_000_000;
        let from_37 = Duration::from_nanos(began + 1_479_000_000);
        let wake_at = Duration::from_nanos(jump.saturating_add_signed(wake * 1_000_000));
        let late = Arc::new(Mutex::new(None));
        let stalls = Arc::new(Mutex::new(Duration::ZERO));
        let (made_late, woke_late) = (late.clone(), stalls.clone());
        let mut queued_before = None;
        let near = Duration::from_nanos(began + 1_000_000_000)..Duration::from_nanos(jump);
        let mut armed = true;
        let wait = Box::new(move |wait: Duration| {
            let start = epoch.elapsed();
            let end = if armed && start + wait >= from_37 {
                armed = false;
                let asleep = Instant::now();
                spin_sleep::sleep(wake_at.saturating_sub(start));
                *made_late.lock().unwrap() = Some((asleep, Instant::now()));
                wake_at.max(start)
            } else {
                spin_sleep::sleep(wait);
                start + wait
            };
            if near.contains(&start) {
                // Per sleep and what ran since the last: small waits must not add up to a stall.
                let queued = waited_to_run().map_or(Duration::ZERO, |now| {
                    now.saturating_sub(queued_before.replace(now).unwrap_or(now))
                });
                let mut most = woke_late.lock().unwrap();
                *most = (*most).max(epoch.elapsed().saturating_sub(end)).max(queued);
            }
        });
        let sender =
            TimecodeSender::start_waiting::<ArtnetSchedule>("test", send, epoch, wait).unwrap();
        sender.feed(Feed {
            track: Some((FrameRate::F25, 0)),
            ..feed(&map)
        });
        let (a, b) = (24_000, 72_000);
        // Rendered well ahead, as the jump is: published before either is heard.
        for (position, at_nanos, generation) in [(0, began, 1), (a, jump, 2)] {
            let anchor = Anchor {
                position,
                at_nanos,
                playing: true,
                generation,
                loads: 0,
            };
            map.publish_in_loop(anchor, Some(b));
        }
        if device_stalls {
            let stall = began + 1_470_000_000;
            while nanos(epoch) + 100_000_000 < stall {
                map.rendered_until(nanos(epoch) + 100_000_000);
                std::thread::sleep(Duration::from_millis(10));
            }
            map.rendered_until(stall);
            let after = (jump + 50_000_000).saturating_sub(nanos(epoch));
            std::thread::sleep(Duration::from_nanos(after));
            map.rendered_until(nanos(epoch) + 100_000_000);
        }
        let after = (jump + 200_000_000).saturating_sub(nanos(epoch));
        std::thread::sleep(Duration::from_nanos(after));
        // A starved sender sends past the jump late, not never.
        let heard = epoch + Duration::from_nanos(jump);
        let until = Instant::now() + Duration::from_secs(2);
        while !sent.lock().unwrap().iter().any(|(at, _)| *at >= heard) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(sender);
        let sent = sent.lock().unwrap().clone();
        let late = *late.lock().unwrap();
        let stalled = *stalls.lock().unwrap();
        let jump = epoch + Duration::from_nanos(jump);
        BeforeAJump {
            sent,
            jump,
            late,
            stalled,
        }
    }

    /// `check` on a run made late as asked, `wake` ms from the jump; not checked when no run of
    /// three was.
    fn wake_late_then(wake: i64, device_stalls: bool, check: impl Fn(&BeforeAJump)) {
        for run in 1..=3 {
            let before = wake_late_before_a_jump(wake, device_stalls);
            if before.as_asked(wake < 0) {
                check(&before);
                return;
            }
            eprintln!(
                "run {run}: not slept as asked, stalled {:?}: {:?}",
                before.stalled,
                before.frames()
            );
            // Linux sleeps as asked unless the machine is starved: else a fault, such as 37 sent
            // early.
            if cfg!(target_os = "linux") && before.stalled < Duration::from_millis(1) {
                panic!("not slept as asked, yet nothing ran late");
            }
        }
        // Past libtest's capture, which shows only what failing tests print.
        let test = std::thread::current().name().unwrap_or("?").to_string();
        let _ = writeln!(
            std::io::stderr(),
            "{test} not checked: the sleeps woke late in every run"
        );
    }

    /// Frame 36 went, then the jump back to 12, with nothing between.
    fn dropped_37(before: &BeforeAJump) {
        let rate = FrameRate::F25;
        let sent = &before.sent;
        let at_36 = sent
            .iter()
            .position(|(_, sent)| *sent == packet(36, rate))
            .unwrap_or_else(|| panic!("frame 36 never went: {:?}", before.frames()));
        assert_eq!(
            sent.get(at_36 + 1).map(|sent| sent.1),
            Some(packet(12, rate)),
            "(frame, ms from the jump): {:?}",
            before.frames()
        );
    }

    #[test]
    fn a_late_wake_still_sends_the_frame_heard_before_a_jump() {
        // 2 ms before the jump, past where reading ahead already sees it.
        wake_late_then(-2, false, |before| {
            let (rate, sent) = (FrameRate::F25, &before.sent);
            let all_37: Vec<usize> = (0..sent.len())
                .filter(|&i| sent[i].1 == packet(37, rate))
                .collect();
            let [last] = all_37[..] else {
                panic!(
                    "frame 37 sent {} times: {:?}",
                    all_37.len(),
                    before.frames()
                );
            };
            assert!(sent[last].0 < before.jump, "{:?}", before.frames());
            assert_eq!(sent[last - 1].1, packet(36, rate));
            assert_eq!(
                sent.get(last + 1).map(|sent| sent.1),
                Some(packet(12, rate))
            );
        });
    }

    #[test]
    fn a_wake_past_the_jump_drops_the_frame_before_it() {
        wake_late_then(10, false, dropped_37);
    }

    #[test]
    fn the_frame_before_a_jump_waits_for_the_device_like_any_other() {
        wake_late_then(-2, true, dropped_37);
    }
}
