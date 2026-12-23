//! ArtTimeCode from the network. Packets come from anyone on the LAN, so each is read into a
//! fixed buffer and dropped at the first thing that is not a timecode Cuebo can use.

use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::Arc;
use std::time::{Duration, Instant};

use timecode::artnet::ARTNET_PORT;
use timecode::{parse_artnet_timecode, FrameRate};

use super::ProblemFlag;
use crate::chase::{InputProblem, SampleKind, TimecodeSample, TimecodeSource};
#[cfg(test)]
use crate::outputs::artnet::own_senders;
use crate::outputs::own::{self, from_own_socket};
use crate::udp::UdpReader;

const BUFFER: usize = 1024;
/// How long a read waits, so dropping the source stops the thread soon.
const WAIT: Duration = Duration::from_millis(50);
const ERROR_PAUSE: Duration = Duration::from_millis(1);

/// Which packets count.
#[derive(Clone, Debug)]
struct Filter {
    /// Address and netmask of the chosen interface.
    subnet: Option<(Ipv4Addr, Ipv4Addr)>,
    stream: Option<u8>,
    own_sender: Option<SocketAddr>,
    /// This machine's addresses, for an own sender bound to every interface.
    local: Vec<IpAddr>,
}

impl Filter {
    fn accepts_source(&self, from: SocketAddr) -> bool {
        let local = |ip: IpAddr| self.local.contains(&ip);
        let own_sender = self
            .own_sender
            .is_some_and(|own| from_own_socket(own, from, local));
        // Cuebo's own Art-Net out, whatever socket it is on at the moment.
        if own_sender || own::ARTNET.sent(from, local) {
            return false;
        }
        match (self.subnet, from.ip()) {
            (None, _) => true,
            (Some((address, mask)), IpAddr::V4(from)) => same_subnet(address, mask, from),
            (Some(_), IpAddr::V6(_)) => false,
        }
    }
}

fn same_subnet(address: Ipv4Addr, mask: Ipv4Addr, other: Ipv4Addr) -> bool {
    let mask = u32::from(mask);
    u32::from(address) & mask == u32::from(other) & mask
}

fn netmask_of(address: Ipv4Addr) -> Option<Ipv4Addr> {
    if_addrs::get_if_addrs()
        .ok()?
        .into_iter()
        .find_map(|interface| match interface.addr {
            if_addrs::IfAddr::V4(v4) if v4.ip == address => Some(v4.netmask),
            _ => None,
        })
}

fn local_addresses() -> Vec<IpAddr> {
    if_addrs::get_if_addrs()
        .map(|found| found.into_iter().map(|interface| interface.ip()).collect())
        .unwrap_or_default()
}

fn read(
    mut socket: UdpReader,
    filter: Filter,
    samples: SyncSender<TimecodeSample>,
    stop: &AtomicBool,
) {
    let mut buffer = [0u8; BUFFER];
    while !stop.load(Ordering::Relaxed) {
        let (length, from) = match socket.recv_from(&mut buffer, WAIT) {
            Ok(received) => received,
            Err(error) if error.kind() == ErrorKind::WouldBlock => continue,
            // On Windows a packet larger than the buffer (elsewhere it is cut short and fails
            // the checks below), or an error that repeats at once: a pause keeps it off a core.
            Err(_) => {
                std::thread::sleep(ERROR_PAUSE);
                continue;
            }
        };
        let now = Instant::now();
        let Some((frame, rate)) = timecode_in(&buffer[..length.min(BUFFER)], filter.stream) else {
            continue;
        };
        // Last: it locks and copies Cuebo's own senders, which only a timecode is worth.
        if !filter.accepts_source(from) {
            continue;
        }
        let _ = samples.try_send(TimecodeSample {
            at: now,
            frame,
            rate,
            kind: SampleKind::Running,
        });
    }
}

fn timecode_in(packet: &[u8], stream: Option<u8>) -> Option<(u64, FrameRate)> {
    let read = parse_artnet_timecode(packet)?;
    if stream.is_some_and(|stream| stream != read.stream_id) {
        return None;
    }
    let frame = read.timecode.to_frame_number(read.rate).ok()?;
    Some((frame, read.rate))
}

/// Listens on every interface, because Linux and macOS deliver no broadcast to a socket bound
/// to one address; `interface` then keeps only senders on its subnet.
pub fn open_artnet(
    interface: Option<Ipv4Addr>,
    stream: Option<u8>,
    own_sender: Option<SocketAddr>,
) -> Result<Box<dyn TimecodeSource>, InputProblem> {
    open_on(ARTNET_PORT, interface, stream, own_sender)
}

pub(crate) fn open_on(
    port: u16,
    interface: Option<Ipv4Addr>,
    stream: Option<u8>,
    own_sender: Option<SocketAddr>,
) -> Result<Box<dyn TimecodeSource>, InputProblem> {
    let subnet = match interface {
        None => None,
        Some(address) => Some((
            address,
            netmask_of(address).ok_or(InputProblem::InputDevice)?,
        )),
    };
    let socket =
        UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)).map_err(|error| match error.kind() {
            ErrorKind::AddrInUse => InputProblem::PortInUse,
            _ => InputProblem::InputDevice,
        })?;
    let socket = UdpReader::new(socket).map_err(|_| InputProblem::InputDevice)?;
    let filter = Filter {
        subnet,
        stream,
        own_sender,
        local: local_addresses(),
    };
    let (samples, received) = super::queue();
    let stop = Arc::new(AtomicBool::new(false));
    let thread = {
        let stop = stop.clone();
        std::thread::Builder::new()
            .name("cuebo-artnet-in".into())
            .spawn(move || read(socket, filter, samples, &stop))
            .map_err(|_| InputProblem::InputDevice)?
    };
    Ok(Box::new(super::Fed::new(
        received,
        ProblemFlag::default(),
        stop,
        Some(thread),
        None,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outputs::artnet::{udp, ArtnetConfig, ArtnetTarget, PacketSink, Udp};
    use timecode::artnet::artnet_timecode_packet;
    use timecode::{FrameRate, Timecode};

    fn free_port() -> u16 {
        UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    fn sender() -> UdpSocket {
        UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap()
    }

    fn packet(text: &str, stream: u8) -> [u8; 19] {
        let rate = FrameRate::F25;
        artnet_timecode_packet(Timecode::parse(text, rate).unwrap(), rate, stream)
    }

    fn frame(text: &str) -> u64 {
        Timecode::parse(text, FrameRate::F25)
            .unwrap()
            .to_frame_number(FrameRate::F25)
            .unwrap()
    }

    /// Polls until `count` samples came or five seconds passed.
    fn collect(source: &mut Box<dyn TimecodeSource>, count: usize) -> Vec<TimecodeSample> {
        let mut found = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while found.len() < count && Instant::now() < deadline {
            source.poll(&mut found);
            std::thread::sleep(Duration::from_millis(2));
        }
        found
    }

    /// Sends a marker until it comes out, so everything sent before has been read. It is sent
    /// again because a burst can overflow the socket's receive buffer.
    fn settle(source: &mut Box<dyn TimecodeSource>, from: &UdpSocket, port: u16) -> Vec<u64> {
        let marker = frame("23:00:00:00");
        let mut frames = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !frames.contains(&marker) && Instant::now() < deadline {
            from.send_to(&packet("23:00:00:00", 0), (Ipv4Addr::LOCALHOST, port))
                .unwrap();
            std::thread::sleep(Duration::from_millis(20));
            let mut found = Vec::new();
            source.poll(&mut found);
            frames.extend(found.iter().map(|sample| sample.frame));
        }
        frames
    }

    #[test]
    fn only_a_timecode_of_the_chosen_stream_is_read() {
        let good = packet("01:02:03:04", 3);
        let read = Some((frame("01:02:03:04"), FrameRate::F25));
        assert_eq!(timecode_in(&good, None), read);
        assert_eq!(timecode_in(&good, Some(3)), read);
        assert_eq!(timecode_in(&good, Some(4)), None);
        let mut dmx = good;
        dmx[8..10].copy_from_slice(&0x5000u16.to_le_bytes());
        assert_eq!(timecode_in(&dmx, None), None);
        assert_eq!(timecode_in(&good[..18], None), None);
    }

    #[test]
    fn a_good_packet_comes_out_with_its_arrival_time() {
        let port = free_port();
        let mut source = open_on(port, None, None, None).unwrap();
        let from = sender();
        let before = Instant::now();
        from.send_to(&packet("01:02:03:04", 0), (Ipv4Addr::LOCALHOST, port))
            .unwrap();
        let found = collect(&mut source, 1);
        assert_eq!(found.len(), 1);
        let sample = found[0];
        assert_eq!(sample.frame, frame("01:02:03:04"));
        assert_eq!(sample.rate, FrameRate::F25);
        assert_eq!(sample.kind, SampleKind::Running);
        assert!(sample.at >= before && sample.at <= Instant::now());
        assert_eq!(source.problem(), None);
    }

    /// Each sender waits as the reader does and so wakes with it: with a read timeout, Windows
    /// loses about 1 packet in 20 then.
    #[test]
    fn a_packet_that_comes_as_a_wait_ends_is_read() {
        const SENT: usize = 40;
        let inputs: Vec<_> = (0..8)
            .map(|_| {
                let port = free_port();
                let source = open_on(port, None, None, None).unwrap();
                let sending = std::thread::spawn(move || {
                    let from = sender();
                    from.set_read_timeout(Some(WAIT)).unwrap();
                    for _ in 0..SENT {
                        let _ = from.recv_from(&mut [0]);
                        from.send_to(&packet("01:02:03:04", 0), (Ipv4Addr::LOCALHOST, port))
                            .unwrap();
                    }
                });
                (source, sending)
            })
            .collect();
        let read: Vec<usize> = inputs
            .into_iter()
            .map(|(mut source, sending)| {
                sending.join().unwrap();
                collect(&mut source, SENT).len()
            })
            .collect();
        assert_eq!(read, [SENT; 8]);
    }

    #[test]
    fn random_bytes_give_nothing_and_the_reader_lives_on() {
        let port = free_port();
        let mut source = open_on(port, None, None, None).unwrap();
        let from = sender();
        let mut seed = 0x1234_5678u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        };
        for round in 0..1000 {
            let length = match round % 4 {
                0 => 19,
                1 => usize::from(next()) % 19,
                2 => 19 + usize::from(next()),
                _ => 1500 + usize::from(next()) * 4,
            };
            let mut bytes: Vec<u8> = (0..length).map(|_| next()).collect();
            // Half keep a real header, so the checks past it are exercised too.
            if round % 2 == 0 && bytes.len() >= 12 {
                bytes[..8].copy_from_slice(b"Art-Net\0");
                bytes[8..10].copy_from_slice(&0x9700u16.to_le_bytes());
                bytes[10..12].copy_from_slice(&14u16.to_be_bytes());
            }
            from.send_to(&bytes, (Ipv4Addr::LOCALHOST, port)).unwrap();
        }
        // Far past the buffer, yet under the 9216 bytes macOS lets a UDP socket send.
        let big = vec![0x41u8; 9_000];
        from.send_to(&big, (Ipv4Addr::LOCALHOST, port)).unwrap();
        let frames = settle(&mut source, &from, port);
        // Random headers can still spell a real timecode; none may be anything else.
        assert!(frames.contains(&frame("23:00:00:00")));
        assert!(frames.iter().all(|&n| n < FrameRate::F30.frames_per_day()));
        assert_eq!(source.problem(), None);
    }

    #[test]
    fn packets_from_our_own_sender_are_dropped() {
        let port = free_port();
        let own = sender();
        let other = sender();
        let mut source = open_on(port, None, None, Some(own.local_addr().unwrap())).unwrap();
        own.send_to(&packet("01:00:00:00", 0), (Ipv4Addr::LOCALHOST, port))
            .unwrap();
        other
            .send_to(&packet("02:00:00:00", 0), (Ipv4Addr::LOCALHOST, port))
            .unwrap();
        let frames = settle(&mut source, &other, port);
        assert!(!frames.contains(&frame("01:00:00:00")));
        assert!(frames.contains(&frame("02:00:00:00")));
    }

    #[test]
    fn an_own_sender_on_every_interface_is_known_by_its_port() {
        let own = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        let port = free_port();
        let mut source = open_on(port, None, None, Some(own.local_addr().unwrap())).unwrap();
        own.send_to(&packet("01:00:00:00", 0), (Ipv4Addr::LOCALHOST, port))
            .unwrap();
        let frames = settle(&mut source, &sender(), port);
        assert!(!frames.contains(&frame("01:00:00:00")));
    }

    fn our_output(target: ArtnetTarget, port: u16) -> Result<Udp, String> {
        let config = ArtnetConfig {
            enabled: true,
            interface: None,
            target,
            offset_frames: 0,
        };
        udp(&config, &[], port)
    }

    #[test]
    fn cuebos_own_art_net_out_is_not_heard() {
        let port = free_port();
        let mut source = open_on(port, None, None, None).unwrap();
        let mut ours = our_output(ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST), port).unwrap();
        ours.send(&packet("01:00:00:00", 0)).unwrap();
        let other = sender();
        other
            .send_to(&packet("02:00:00:00", 0), (Ipv4Addr::LOCALHOST, port))
            .unwrap();
        let frames = settle(&mut source, &other, port);
        assert!(!frames.contains(&frame("01:00:00:00")));
        assert!(frames.contains(&frame("02:00:00:00")));
    }

    #[test]
    fn cuebos_own_broadcast_is_not_heard() {
        let port = free_port();
        let mut source = open_on(port, None, None, None).unwrap();
        let Ok(mut ours) = our_output(ArtnetTarget::Broadcast, port) else {
            return;
        };
        let other = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        other.set_broadcast(true).unwrap();
        // A machine without a route for broadcast cannot run this test.
        if ours.send(&packet("01:00:00:00", 0)).is_err()
            || other
                .send_to(&packet("02:00:00:00", 0), (Ipv4Addr::BROADCAST, port))
                .is_err()
        {
            return;
        }
        let frames = settle(&mut source, &sender(), port);
        if !frames.contains(&frame("02:00:00:00")) {
            return;
        }
        assert!(!frames.contains(&frame("01:00:00:00")));
    }

    /// Returns the interfaces it could run on: one whose broadcast comes back to this machine.
    fn own_broadcast_on_each_interface_is_not_heard() -> usize {
        let mut ran = 0;
        for interface in crate::outputs::net::interfaces() {
            let port = free_port();
            let mut source = open_on(port, None, None, None).unwrap();
            let config = ArtnetConfig {
                enabled: true,
                interface: Some(interface.name.clone()),
                target: ArtnetTarget::Broadcast,
                offset_frames: 0,
            };
            let Ok(mut ours) = udp(&config, std::slice::from_ref(&interface), port) else {
                continue;
            };
            let Ok(other) = UdpSocket::bind((interface.address, 0)) else {
                continue;
            };
            let to = (interface.broadcast, port);
            let sent = other.set_broadcast(true).is_ok()
                && ours.send(&packet("01:00:00:00", 0)).is_ok()
                && other.send_to(&packet("02:00:00:00", 0), to).is_ok();
            if !sent {
                continue;
            }
            let frames = settle(&mut source, &sender(), port);
            if !frames.contains(&frame("02:00:00:00")) {
                continue;
            }
            assert!(
                !frames.contains(&frame("01:00:00:00")),
                "heard our own broadcast on {}",
                interface.name
            );
            ran += 1;
        }
        ran
    }

    #[test]
    fn cuebos_own_broadcast_on_an_interface_is_not_heard() {
        // Machines without a network that loops broadcast back have nothing to check.
        let ran = own_broadcast_on_each_interface_is_not_heard();
        if std::env::var_os("CUEBO_REQUIRE_BROADCAST").is_some() {
            assert!(ran > 0, "no interface delivered its broadcast back");
        }
    }

    #[test]
    fn a_closed_output_is_no_longer_ours() {
        let ours = our_output(ArtnetTarget::Unicast(Ipv4Addr::LOCALHOST), free_port()).unwrap();
        let address = ours.socket_address();
        assert!(own_senders().contains(&address));
        drop(ours);
        assert!(!own_senders().contains(&address));
    }

    #[test]
    fn only_the_chosen_stream_comes_out() {
        let port = free_port();
        let mut source = open_on(port, None, Some(0), None).unwrap();
        let from = sender();
        from.send_to(&packet("03:00:00:00", 4), (Ipv4Addr::LOCALHOST, port))
            .unwrap();
        from.send_to(&packet("04:00:00:00", 0), (Ipv4Addr::LOCALHOST, port))
            .unwrap();
        let frames = settle(&mut source, &from, port);
        assert!(!frames.contains(&frame("03:00:00:00")));
        assert!(frames.contains(&frame("04:00:00:00")));
    }

    #[test]
    fn an_interface_keeps_its_own_subnet() {
        let port = free_port();
        let mut source = open_on(port, Some(Ipv4Addr::LOCALHOST), None, None).unwrap();
        let from = sender();
        from.send_to(&packet("05:00:00:00", 0), (Ipv4Addr::LOCALHOST, port))
            .unwrap();
        assert!(settle(&mut source, &from, port).contains(&frame("05:00:00:00")));

        let mask = Ipv4Addr::new(255, 255, 255, 0);
        let lan = Ipv4Addr::new(192, 168, 1, 10);
        assert!(same_subnet(lan, mask, Ipv4Addr::new(192, 168, 1, 77)));
        assert!(!same_subnet(lan, mask, Ipv4Addr::new(192, 168, 2, 77)));
        let filter = Filter {
            subnet: Some((lan, mask)),
            stream: None,
            own_sender: None,
            local: Vec::new(),
        };
        assert!(!filter.accepts_source("10.0.0.5:6454".parse().unwrap()));
        assert!(filter.accepts_source("192.168.1.20:6454".parse().unwrap()));
        assert!(!filter.accepts_source("[::1]:6454".parse().unwrap()));
    }

    #[test]
    fn an_unknown_interface_is_an_input_device_problem() {
        let missing = Ipv4Addr::new(203, 0, 113, 254);
        assert_eq!(
            open_on(free_port(), Some(missing), None, None).err(),
            Some(InputProblem::InputDevice)
        );
    }

    #[test]
    fn a_port_already_held_is_port_in_use() {
        let held = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        let port = held.local_addr().unwrap().port();
        assert_eq!(
            open_on(port, None, None, None).err(),
            Some(InputProblem::PortInUse)
        );
    }
}
