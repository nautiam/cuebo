//! Listens for OSC commands from other programs and hands them to the window as events.
//!
//! One thread reads one UDP socket. Nothing here touches the project, the settings or Show Mode:
//! a command is only passed on, and the window decides what it does with it. Only `ping` and
//! `version` are answered here, to the sender, as they need no window.

use std::collections::HashMap;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cuebo_engine::UdpReader;
use cuebo_osc::{decode, encode, Arg, Message, MAX_PACKET};
use serde::Serialize;

use crate::settings::OscListen;

const RATE_PER_SECOND: u32 = 50;
const MAX_SOURCES: usize = 256;
const WINDOW: Duration = Duration::from_secs(1);
/// How long a read waits, which is also how long stopping can take.
const POLL: Duration = Duration::from_millis(100);
/// Counters reach the window at most this often, so a flood does not become a flood of events.
const STATUS_EVERY: Duration = Duration::from_millis(250);

/// The addresses of the socket Cuebo sends from, so it never hears itself.
type Own = Arc<dyn Fn() -> Vec<SocketAddr> + Send + Sync>;

/// The IPv4 address of a network interface, by the name the settings keep.
pub fn interface_address(name: &str) -> Option<Ipv4Addr> {
    cuebo_engine::interfaces()
        .into_iter()
        .find(|interface| interface.name == name)
        .map(|interface| interface.address)
}

pub fn own_send_addresses() -> Vec<SocketAddr> {
    cuebo_engine::osc_send_addresses()
}

/// The interfaces are read only once a socket bound to 0.0.0.0 needs them.
fn sent_by(own: &[SocketAddr], from: SocketAddrV4, local: impl Fn() -> Vec<Ipv4Addr>) -> bool {
    let mut addresses: Option<Vec<Ipv4Addr>> = None;
    own.iter().any(|own| {
        cuebo_engine::from_own_socket(*own, SocketAddr::V4(from), |_| {
            addresses.get_or_insert_with(&local).contains(from.ip())
        })
    })
}

fn local_addresses() -> Vec<Ipv4Addr> {
    (cuebo_engine::interfaces().into_iter())
        .map(|interface| interface.address)
        .collect()
}

// A forged group or broadcast source would send the answer to the whole network.
fn answerable(from: SocketAddrV4, broadcasts: &mut Broadcasts, now: Instant) -> bool {
    let ip = from.ip();
    from.port() != 0
        && !ip.is_multicast()
        && !ip.is_broadcast()
        && !ip.is_unspecified()
        && !broadcasts.contains(ip, now)
}

const BROADCASTS_FOR: Duration = Duration::from_secs(1);

/// Read again at most once a second: a system call on the listening thread for every answer
/// would let a flood of pings hold up the commands.
struct Broadcasts {
    read: fn() -> Vec<Ipv4Addr>,
    addresses: Vec<Ipv4Addr>,
    read_at: Option<Instant>,
}

impl Broadcasts {
    fn new(read: fn() -> Vec<Ipv4Addr>) -> Self {
        Self {
            read,
            addresses: Vec::new(),
            read_at: None,
        }
    }

    fn contains(&mut self, ip: &Ipv4Addr, now: Instant) -> bool {
        let stale = self
            .read_at
            .is_none_or(|at| now.saturating_duration_since(at) >= BROADCASTS_FOR);
        if stale {
            self.addresses = (self.read)();
            self.read_at = Some(now);
        }
        self.addresses.contains(ip)
    }
}

fn broadcast_addresses() -> Vec<Ipv4Addr> {
    (cuebo_engine::interfaces().into_iter())
        // A point-to-point link's "broadcast" is its own address.
        .filter(|interface| interface.broadcast != interface.address)
        .map(|interface| interface.broadcast)
        .collect()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum TrackRef {
    Number(u32),
    Name(String),
}

/// The event `osc://command`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Command {
    pub command: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cue: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track: Option<TrackRef>,
    /// For `abloop`: on or off; none toggles.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    #[serde(rename = "startSeconds", skip_serializing_if = "Option::is_none")]
    pub start_seconds: Option<f64>,
    #[serde(rename = "endSeconds", skip_serializing_if = "Option::is_none")]
    pub end_seconds: Option<f64>,
    /// On the 0–255 scale: the level for `volumeSet`, the signed step for `volumeAdjust`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
}

impl Command {
    fn named(command: &'static str) -> Self {
        Self {
            command,
            seconds: None,
            cue: None,
            track: None,
            on: None,
            start_seconds: None,
            end_seconds: None,
            value: None,
        }
    }
}

/// A number that came as an int or a float, as the sender wrote it.
fn number(arg: &Arg) -> Option<f64> {
    match arg {
        Arg::Int(n) => Some(f64::from(*n)),
        // Through the text, so 12.3 stays 12.3 and does not become 12.300000190734863.
        Arg::Float(f) if f.is_finite() => f.to_string().parse().ok(),
        _ => None,
    }
}

fn seconds(arg: &Arg) -> Option<f64> {
    number(arg).filter(|s| *s >= 0.0)
}

fn switch(arg: &Arg) -> Option<bool> {
    match arg {
        Arg::True => Some(true),
        Arg::False => Some(false),
        _ => {
            let n = number(arg)?;
            (n == 0.0 || n == 1.0).then_some(n == 1.0)
        }
    }
}

fn cue_label(arg: &Arg) -> Option<String> {
    match arg {
        Arg::Int(n) => Some(n.to_string()),
        Arg::Float(f) if f.is_finite() => Some(f.to_string()),
        Arg::Str(text) if !text.trim().is_empty() => Some(text.clone()),
        _ => None,
    }
}

fn track_ref(arg: &Arg) -> Option<TrackRef> {
    match arg {
        Arg::Int(n) => u32::try_from(*n)
            .ok()
            .filter(|n| *n >= 1)
            .map(TrackRef::Number),
        Arg::Float(f) if f.is_finite() && f.fract() == 0.0 && (1.0..=1e9).contains(f) => {
            Some(TrackRef::Number(*f as u32))
        }
        Arg::Str(text) if !text.trim().is_empty() => Some(TrackRef::Name(text.clone())),
        _ => None,
    }
}

const VOLUME_MAX: f64 = 255.0;

/// The command an address and its arguments mean; None for an address Cuebo does not answer to
/// or an argument of the wrong type. Commands that take no argument ignore any that come; `abloop`
/// toggles with none and sets with one.
pub fn command_of(message: &Message) -> Option<Command> {
    let one = |args: &[Arg]| match args {
        [arg] => Some(arg.clone()),
        _ => None,
    };
    let args = message.args.as_slice();
    let command = match message.address.as_str() {
        "/cuebo/transport/play" => Command::named("play"),
        "/cuebo/transport/pause" => Command::named("pause"),
        "/cuebo/transport/stop" => Command::named("stop"),
        "/cuebo/transport/playpause" => Command::named("playPause"),
        "/cuebo/cue/next" => Command::named("cueNext"),
        "/cuebo/cue/prev" => Command::named("cuePrev"),
        "/cuebo/track/next" => Command::named("trackNext"),
        "/cuebo/track/prev" => Command::named("trackPrev"),
        "/cuebo/chase/stop" => Command::named("stopChasing"),
        "/cuebo/label/show" => Command::named("labelShow"),
        "/cuebo/label/hide" => Command::named("labelHide"),
        "/cuebo/project/save" => Command::named("projectSave"),
        "/cuebo/volume/set" => Command {
            value: Some(number(&one(args)?)?.clamp(0.0, VOLUME_MAX)),
            ..Command::named("volumeSet")
        },
        "/cuebo/volume/adjust" => Command {
            value: Some(number(&one(args)?)?.clamp(-VOLUME_MAX, VOLUME_MAX)),
            ..Command::named("volumeAdjust")
        },
        "/cuebo/transport/goto" => {
            let seconds = seconds(&one(args)?)?;
            Command {
                seconds: Some(seconds),
                ..Command::named("goto")
            }
        }
        "/cuebo/cue/goto" => Command {
            cue: Some(cue_label(&one(args)?)?),
            ..Command::named("cueGoto")
        },
        "/cuebo/track/select" => Command {
            track: Some(track_ref(&one(args)?)?),
            ..Command::named("trackSelect")
        },
        "/cuebo/abloop" => Command {
            on: match args {
                [] => None,
                [arg] => Some(switch(arg)?),
                _ => return None,
            },
            ..Command::named("abloop")
        },
        "/cuebo/abloop/set" => match args {
            [start, end] => Command {
                start_seconds: Some(seconds(start)?),
                end_seconds: Some(seconds(end)?),
                ..Command::named("abloopSet")
            },
            _ => return None,
        },
        _ => return None,
    };
    Some(command)
}

/// The answer to a question the shell takes itself, for the address it came from.
fn reply_of(message: &Message) -> Option<(&'static str, Message)> {
    match message.address.as_str() {
        "/cuebo/system/ping" => Some((
            "ping",
            Message {
                address: "/cuebo/system/pong".into(),
                args: vec![],
            },
        )),
        // Never with an argument: the answer has one, so a sender that is another Cuebo, or a
        // forged source that is this one, gets no answer to the answer.
        "/cuebo/system/version" if message.args.is_empty() => Some((
            "version",
            Message {
                address: "/cuebo/system/version".into(),
                args: vec![Arg::Str(env!("CARGO_PKG_VERSION").into())],
            },
        )),
        _ => None,
    }
}

/// At most 50 messages a second from one source address, and a table that cannot grow past
/// 256 sources: a source that finds it full is refused until an old one's second is over.
struct RateLimit {
    sources: HashMap<Ipv4Addr, (Instant, u32)>,
    max_sources: usize,
}

impl RateLimit {
    fn new(max_sources: usize) -> Self {
        Self {
            sources: HashMap::new(),
            max_sources,
        }
    }

    // A fixed window per source: simple, and the burst it allows is at most twice the rate.
    fn allow(&mut self, source: Ipv4Addr, now: Instant) -> bool {
        if let Some((start, count)) = self.sources.get_mut(&source) {
            if now.saturating_duration_since(*start) >= WINDOW {
                *start = now;
                *count = 1;
                return true;
            }
            if *count < RATE_PER_SECOND {
                *count += 1;
                return true;
            }
            return false;
        }
        if self.sources.len() >= self.max_sources {
            self.sources
                .retain(|_, entry| now.saturating_duration_since(entry.0) < WINDOW);
            if self.sources.len() >= self.max_sources {
                return false;
            }
        }
        self.sources.insert(source, (now, 1));
        true
    }
}

/// What to do with each packet, and the counts that go to the window.
pub struct Inbox {
    allowed: Vec<Ipv4Addr>,
    own: Own,
    limits: RateLimit,
    pub received: u64,
    pub dropped: u64,
    pub last: Option<&'static str>,
    /// For the sender of the packet just handled.
    pub replies: Vec<Message>,
    broadcasts: Broadcasts,
}

impl Inbox {
    pub fn new(allowed: Vec<Ipv4Addr>, own: Own) -> Self {
        Self::with_max_sources(allowed, own, MAX_SOURCES)
    }

    fn with_max_sources(allowed: Vec<Ipv4Addr>, own: Own, max_sources: usize) -> Self {
        Self {
            allowed,
            own,
            limits: RateLimit::new(max_sources),
            received: 0,
            dropped: 0,
            last: None,
            replies: Vec::new(),
            broadcasts: Broadcasts::new(broadcast_addresses),
        }
    }

    fn refuse(&mut self) {
        self.received += 1;
        self.dropped += 1;
    }

    /// A read that failed: counted as a packet that was dropped.
    pub fn failed_read(&mut self) {
        self.refuse();
    }

    /// Adds the commands in one packet to `out`.
    pub fn handle(
        &mut self,
        packet: &[u8],
        from: SocketAddr,
        now: Instant,
        out: &mut Vec<Command>,
    ) {
        let SocketAddr::V4(from) = from else {
            self.refuse();
            return;
        };
        // Its own messages are not counted at all.
        if sent_by(&(self.own)(), from, local_addresses) {
            return;
        }
        let refused = packet.len() > MAX_PACKET
            || (!self.allowed.is_empty() && !self.allowed.contains(from.ip()));
        if refused {
            self.refuse();
            return;
        }
        let Ok(messages) = decode(packet) else {
            self.refuse();
            return;
        };
        // One answer a packet: a bundle of questions must not turn into a burst of answers.
        let mut answered = false;
        for message in messages {
            self.received += 1;
            if !self.limits.allow(*from.ip(), now) {
                self.dropped += 1;
                continue;
            }
            if let Some((name, reply)) = reply_of(&message) {
                if answered || !answerable(from, &mut self.broadcasts, now) {
                    self.dropped += 1;
                } else {
                    answered = true;
                    self.last = Some(name);
                    self.replies.push(reply);
                }
                continue;
            }
            match command_of(&message) {
                Some(command) => {
                    self.last = Some(command.command);
                    out.push(command);
                }
                None => self.dropped += 1,
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    PortInUse,
    InputInterface,
    AllowedSenders,
}

impl Problem {
    fn code(self) -> &'static str {
        match self {
            Problem::PortInUse => "portInUse",
            Problem::InputInterface => "inputInterface",
            Problem::AllowedSenders => "allowedSenders",
        }
    }
}

/// The `in` half of the OSC status.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InStatus {
    pub state: &'static str,
    pub problem: Option<&'static str>,
    pub received: u64,
    pub dropped: u64,
    pub last_command: Option<String>,
}

impl InStatus {
    fn with(state: &'static str, problem: Option<&'static str>) -> Self {
        Self {
            state,
            problem,
            received: 0,
            dropped: 0,
            last_command: None,
        }
    }
}

impl Default for InStatus {
    fn default() -> Self {
        Self::with("off", None)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OutStatus {
    pub name: String,
    pub state: &'static str,
    pub sent: u64,
    pub missed: u64,
}

/// The `osc` part of `engine://status`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OscPayload {
    pub out: Vec<OutStatus>,
    #[serde(rename = "in")]
    pub input: InStatus,
}

#[derive(Default)]
struct Shared {
    status: Mutex<InStatus>,
    on_command: OnceLock<Box<dyn Fn(Command) + Send + Sync>>,
    on_change: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl Shared {
    fn changed(&self) {
        if let Some(tell) = self.on_change.get() {
            tell();
        }
    }
}

struct Listener {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// Read by the tests, which bind port 0.
    #[cfg_attr(not(test), allow(dead_code))]
    local: SocketAddr,
}

impl Listener {
    fn start(
        address: Ipv4Addr,
        port: u16,
        allowed: Vec<Ipv4Addr>,
        own: Own,
        shared: Arc<Shared>,
    ) -> Result<Self, Problem> {
        let socket = UdpSocket::bind((address, port)).map_err(|error| match error.kind() {
            io::ErrorKind::AddrNotAvailable => Problem::InputInterface,
            // Also a port the system does not let this user have.
            _ => Problem::PortInUse,
        })?;
        let local = socket.local_addr().map_err(|_| Problem::PortInUse)?;
        let socket = UdpReader::new(socket).map_err(|_| Problem::PortInUse)?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("cuebo-osc-in".into())
            .spawn(move || run(socket, &flag, Inbox::new(allowed, own), &shared))
            .map_err(|_| Problem::PortInUse)?;
        Ok(Self {
            stop,
            thread: Some(thread),
            local,
        })
    }

    /// Returns when the thread is gone and the port is free again.
    fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(mut socket: UdpReader, stop: &AtomicBool, mut inbox: Inbox, shared: &Shared) {
    // One byte more than the longest packet, so a longer one shows as longer and not as equal.
    let mut buffer = [0u8; MAX_PACKET + 1];
    let mut commands = Vec::new();
    let mut reply = Vec::new();
    let mut shown = (0, 0);
    let mut last_shown = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        match socket.recv_from(&mut buffer, POLL) {
            Ok((length, from)) => {
                inbox.handle(&buffer[..length], from, Instant::now(), &mut commands);
                if let Some(pass) = shared.on_command.get() {
                    for command in commands.drain(..) {
                        pass(command);
                    }
                }
                commands.clear();
                for message in inbox.replies.drain(..) {
                    reply.clear();
                    // From the socket asked: senders match the answer by the port they sent to.
                    if encode(&message, &mut reply).is_ok() {
                        let _ = socket.send_to(&reply, from);
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(_) => {
                // Windows reports a datagram that does not fit as an error. Not a busy loop.
                inbox.failed_read();
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let counts = (inbox.received, inbox.dropped);
        if counts != shown && last_shown.elapsed() >= STATUS_EVERY {
            shown = counts;
            last_shown = Instant::now();
            {
                let mut status = lock(&shared.status);
                status.received = counts.0;
                status.dropped = counts.1;
                status.last_command = inbox.last.map(str::to_string);
            }
            shared.changed();
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Key {
    interface: Option<String>,
    port: u16,
    allowed: Vec<String>,
}

#[derive(Default)]
struct Slot {
    /// What was last asked for, even when it failed.
    key: Option<Key>,
    listener: Option<Listener>,
}

/// The listener for OSC commands: opened, replaced or closed as the settings say.
pub struct OscIn {
    shared: Arc<Shared>,
    slot: Mutex<Slot>,
    own: Own,
}

impl Default for OscIn {
    fn default() -> Self {
        Self::new(Arc::new(own_send_addresses))
    }
}

impl OscIn {
    pub fn new(own: Own) -> Self {
        Self {
            shared: Arc::new(Shared::default()),
            slot: Mutex::new(Slot::default()),
            own,
        }
    }

    /// `on_command` gets every command that came in; `on_change` is told when the status did.
    pub fn connect(
        &self,
        on_command: Box<dyn Fn(Command) + Send + Sync>,
        on_change: Box<dyn Fn() + Send + Sync>,
    ) {
        let _ = self.shared.on_command.set(on_command);
        let _ = self.shared.on_change.set(on_change);
    }

    pub fn status(&self) -> InStatus {
        lock(&self.shared.status).clone()
    }

    /// The listener the settings ask for. The same settings again change nothing, unless the
    /// last try failed: saving them again is the way to try once more.
    pub fn apply(&self, listen: &OscListen, address_of: &dyn Fn(&str) -> Option<Ipv4Addr>) {
        let mut slot = lock(&self.slot);
        let wanted = listen.enabled.then(|| Key {
            interface: listen.interface.clone(),
            port: listen.port,
            allowed: listen.allowed.clone(),
        });
        let failed = lock(&self.shared.status).state == "failed";
        if slot.key == wanted && !failed {
            return;
        }
        // Closed first, so a new listener on the same port finds it free.
        if let Some(old) = slot.listener.take() {
            old.stop();
        }
        slot.key.clone_from(&wanted);
        let status = match wanted {
            None => InStatus::default(),
            Some(key) => match self.open(&key, address_of) {
                Ok(listener) => {
                    slot.listener = Some(listener);
                    InStatus::with("listening", None)
                }
                Err(problem) => InStatus::with("failed", Some(problem.code())),
            },
        };
        *lock(&self.shared.status) = status;
        self.shared.changed();
    }

    fn open(
        &self,
        key: &Key,
        address_of: &dyn Fn(&str) -> Option<Ipv4Addr>,
    ) -> Result<Listener, Problem> {
        let address = match &key.interface {
            None => Ipv4Addr::LOCALHOST,
            Some(name) => address_of(name).ok_or(Problem::InputInterface)?,
        };
        let allowed: Vec<Ipv4Addr> = key
            .allowed
            .iter()
            .filter_map(|one| one.trim().parse().ok())
            .collect();
        // An empty list hears every sender, so a list with none readable must not become one.
        if allowed.is_empty() && !key.allowed.is_empty() {
            return Err(Problem::AllowedSenders);
        }
        Listener::start(
            address,
            key.port,
            allowed,
            Arc::clone(&self.own),
            Arc::clone(&self.shared),
        )
    }

    pub fn stop(&self) {
        let mut slot = lock(&self.slot);
        slot.key = None;
        if let Some(old) = slot.listener.take() {
            old.stop();
        }
        *lock(&self.shared.status) = InStatus::default();
    }

    pub fn payload(&self) -> OscPayload {
        OscPayload {
            out: Vec::new(),
            input: self.status(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::mpsc;

    // Only ever waited out by a failing test: a loaded machine took over 2 s for five sends.
    const WAIT: Duration = Duration::from_secs(10);

    fn packet(address: &str, args: Vec<Arg>) -> Vec<u8> {
        let mut out = Vec::new();
        let message = Message {
            address: address.into(),
            args,
        };
        encode(&message, &mut out).unwrap();
        out
    }

    fn from(octets: [u8; 4]) -> SocketAddr {
        SocketAddr::from((octets, 9000))
    }

    fn nobody() -> Own {
        Arc::new(own_send_addresses)
    }

    fn handle(inbox: &mut Inbox, bytes: &[u8], source: SocketAddr) -> Vec<Command> {
        let mut out = Vec::new();
        inbox.handle(bytes, source, Instant::now(), &mut out);
        out
    }

    fn no_interfaces(_: &str) -> Option<Ipv4Addr> {
        None
    }

    /// Every address of the table, with an argument that is right for it.
    fn table() -> Vec<(&'static str, Vec<Arg>, serde_json::Value)> {
        let plain = |address, command| (address, vec![], json!({ "command": command }));
        vec![
            plain("/cuebo/transport/play", "play"),
            plain("/cuebo/transport/pause", "pause"),
            plain("/cuebo/transport/stop", "stop"),
            plain("/cuebo/transport/playpause", "playPause"),
            (
                "/cuebo/transport/goto",
                vec![Arg::Float(12.5)],
                json!({ "command": "goto", "seconds": 12.5 }),
            ),
            (
                "/cuebo/transport/goto",
                vec![Arg::Int(30)],
                json!({ "command": "goto", "seconds": 30.0 }),
            ),
            plain("/cuebo/cue/next", "cueNext"),
            plain("/cuebo/cue/prev", "cuePrev"),
            (
                "/cuebo/cue/goto",
                vec![Arg::Float(2.5)],
                json!({ "command": "cueGoto", "cue": "2.5" }),
            ),
            (
                "/cuebo/cue/goto",
                vec![Arg::Int(3)],
                json!({ "command": "cueGoto", "cue": "3" }),
            ),
            (
                "/cuebo/cue/goto",
                vec![Arg::Str("Chorus".into())],
                json!({ "command": "cueGoto", "cue": "Chorus" }),
            ),
            (
                "/cuebo/track/select",
                vec![Arg::Int(2)],
                json!({ "command": "trackSelect", "track": 2 }),
            ),
            (
                "/cuebo/track/select",
                vec![Arg::Str("Opening".into())],
                json!({ "command": "trackSelect", "track": "Opening" }),
            ),
            plain("/cuebo/track/next", "trackNext"),
            plain("/cuebo/track/prev", "trackPrev"),
            plain("/cuebo/chase/stop", "stopChasing"),
            plain("/cuebo/label/show", "labelShow"),
            plain("/cuebo/label/hide", "labelHide"),
            plain("/cuebo/project/save", "projectSave"),
            (
                "/cuebo/volume/set",
                vec![Arg::Int(128)],
                json!({ "command": "volumeSet", "value": 128.0 }),
            ),
            (
                "/cuebo/volume/set",
                vec![Arg::Float(12.5)],
                json!({ "command": "volumeSet", "value": 12.5 }),
            ),
            (
                "/cuebo/volume/set",
                vec![Arg::Int(300)],
                json!({ "command": "volumeSet", "value": 255.0 }),
            ),
            (
                "/cuebo/volume/set",
                vec![Arg::Float(-4.0)],
                json!({ "command": "volumeSet", "value": 0.0 }),
            ),
            (
                "/cuebo/volume/adjust",
                vec![Arg::Int(-10)],
                json!({ "command": "volumeAdjust", "value": -10.0 }),
            ),
            (
                "/cuebo/volume/adjust",
                vec![Arg::Float(0.5)],
                json!({ "command": "volumeAdjust", "value": 0.5 }),
            ),
            (
                "/cuebo/volume/adjust",
                vec![Arg::Int(1000)],
                json!({ "command": "volumeAdjust", "value": 255.0 }),
            ),
            plain("/cuebo/abloop", "abloop"),
            (
                "/cuebo/abloop",
                vec![Arg::Int(1)],
                json!({ "command": "abloop", "on": true }),
            ),
            (
                "/cuebo/abloop",
                vec![Arg::Float(0.0)],
                json!({ "command": "abloop", "on": false }),
            ),
            (
                "/cuebo/abloop",
                vec![Arg::True],
                json!({ "command": "abloop", "on": true }),
            ),
            (
                "/cuebo/abloop/set",
                vec![Arg::Float(12.5), Arg::Int(30)],
                json!({ "command": "abloopSet", "startSeconds": 12.5, "endSeconds": 30.0 }),
            ),
        ]
    }

    #[test]
    fn every_command_of_the_table_maps_to_its_event() {
        let mut inbox = Inbox::new(vec![], nobody());
        // One source each, so the rate limit has nothing to say here.
        for (n, (address, args, expected)) in table().into_iter().enumerate() {
            let source = from([10, 0, 0, n as u8 + 1]);
            let commands = handle(&mut inbox, &packet(address, args), source);
            assert_eq!(commands.len(), 1, "{address}");
            assert_eq!(serde_json::to_value(&commands[0]).unwrap(), expected);
        }
        assert_eq!(inbox.dropped, 0);
    }

    #[test]
    fn an_unknown_address_or_a_wrong_argument_is_counted_and_dropped() {
        let mut inbox = Inbox::new(vec![], nobody());
        let source = from([10, 0, 0, 1]);
        let bad = [
            packet("/cuebo/unknown", vec![]),
            packet("/other/transport/play", vec![]),
            packet("/cuebo/transport/goto", vec![]),
            packet("/cuebo/transport/goto", vec![Arg::Str("12".into())]),
            packet("/cuebo/transport/goto", vec![Arg::Float(-1.0)]),
            packet("/cuebo/transport/goto", vec![Arg::Float(f32::NAN)]),
            packet("/cuebo/transport/goto", vec![Arg::Int(1), Arg::Int(2)]),
            packet("/cuebo/cue/goto", vec![Arg::True]),
            packet("/cuebo/cue/goto", vec![Arg::Str("  ".into())]),
            packet("/cuebo/track/select", vec![Arg::Int(0)]),
            packet("/cuebo/track/select", vec![Arg::Int(-3)]),
            packet("/cuebo/track/select", vec![Arg::Float(1.5)]),
            packet("/cuebo/track/select", vec![Arg::False]),
            packet("/cuebo/abloop", vec![Arg::Int(2)]),
            packet("/cuebo/abloop", vec![Arg::Float(0.5)]),
            packet("/cuebo/abloop", vec![Arg::Str("on".into())]),
            packet("/cuebo/abloop", vec![Arg::Int(1), Arg::Int(0)]),
            packet("/cuebo/abloop/set", vec![]),
            packet("/cuebo/abloop/set", vec![Arg::Float(1.0)]),
            packet("/cuebo/abloop/set", vec![Arg::Float(-1.0), Arg::Float(2.0)]),
            packet(
                "/cuebo/abloop/set",
                vec![Arg::Float(1.0), Arg::Float(f32::NAN)],
            ),
            packet(
                "/cuebo/abloop/set",
                vec![Arg::Float(1.0), Arg::Str("2".into())],
            ),
            packet(
                "/cuebo/abloop/set",
                vec![Arg::Int(1), Arg::Int(2), Arg::Int(3)],
            ),
            packet("/cuebo/volume/set", vec![]),
            packet("/cuebo/volume/set", vec![Arg::Str("128".into())]),
            packet("/cuebo/volume/set", vec![Arg::True]),
            packet("/cuebo/volume/set", vec![Arg::Float(f32::NAN)]),
            packet("/cuebo/volume/set", vec![Arg::Float(f32::INFINITY)]),
            packet("/cuebo/volume/set", vec![Arg::Int(1), Arg::Int(2)]),
            packet("/cuebo/volume/adjust", vec![]),
            packet("/cuebo/volume/adjust", vec![Arg::Str("+1".into())]),
            packet("/cuebo/volume/adjust", vec![Arg::Float(f32::NEG_INFINITY)]),
            packet("/cuebo/volume/adjust", vec![Arg::Int(1), Arg::Int(1)]),
            packet("/cuebo/volume", vec![Arg::Int(1)]),
            packet("/cuebo/label", vec![]),
        ];
        for bytes in &bad {
            assert!(handle(&mut inbox, bytes, source).is_empty());
        }
        assert_eq!(inbox.received, bad.len() as u64);
        assert_eq!(inbox.dropped, bad.len() as u64);
        assert_eq!(inbox.last, None);
    }

    #[test]
    fn a_whole_number_float_selects_a_track_by_place() {
        let mut inbox = Inbox::new(vec![], nobody());
        let bytes = packet("/cuebo/track/select", vec![Arg::Float(3.0)]);
        let commands = handle(&mut inbox, &bytes, from([10, 0, 0, 1]));
        assert_eq!(commands[0].track, Some(TrackRef::Number(3)));
    }

    #[test]
    fn a_packet_that_is_too_long_or_not_osc_is_dropped() {
        let mut inbox = Inbox::new(vec![], nobody());
        let source = from([10, 0, 0, 1]);
        assert!(handle(&mut inbox, &[0u8; MAX_PACKET + 1], source).is_empty());
        assert!(handle(&mut inbox, b"hello", source).is_empty());
        assert!(handle(&mut inbox, b"", source).is_empty());
        assert_eq!((inbox.received, inbox.dropped), (3, 3));
    }

    #[test]
    fn a_thousand_random_packets_do_not_panic() {
        let mut inbox = Inbox::new(vec![], nobody());
        // xorshift: the same packets every run, with no crate for it.
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let start = Instant::now();
        for n in 0..1000u32 {
            let length = (next() % 1100) as usize;
            let mut bytes: Vec<u8> = (0..length).map(|_| next() as u8).collect();
            if n % 2 == 0 {
                // Half of them begin like a real command, to get past the first checks.
                let mut head = packet("/cuebo/transport/goto", vec![Arg::Float(1.0)]);
                head.extend_from_slice(&bytes);
                bytes = head;
            }
            let source = from([10, 0, (n / 256) as u8, n as u8]);
            let mut out = Vec::new();
            inbox.handle(&bytes, source, start, &mut out);
        }
        assert!(inbox.received >= 1000);
    }

    #[test]
    fn a_source_over_fifty_a_second_is_dropped_and_the_others_still_pass() {
        let mut inbox = Inbox::new(vec![], nobody());
        let now = Instant::now();
        let play = packet("/cuebo/transport/play", vec![]);
        let loud = from([10, 0, 0, 1]);
        let quiet = from([10, 0, 0, 2]);
        let mut passed = 0;
        for _ in 0..80 {
            let mut out = Vec::new();
            inbox.handle(&play, loud, now, &mut out);
            passed += out.len();
        }
        assert_eq!(passed, 50);
        assert_eq!(inbox.dropped, 30);
        let mut out = Vec::new();
        inbox.handle(&play, quiet, now, &mut out);
        assert_eq!(out.len(), 1);
        // The next second starts over.
        let mut out = Vec::new();
        inbox.handle(&play, loud, now + Duration::from_millis(1001), &mut out);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn the_table_of_sources_cannot_grow_past_its_size() {
        let mut inbox = Inbox::with_max_sources(vec![], nobody(), 4);
        let now = Instant::now();
        let play = packet("/cuebo/transport/play", vec![]);
        let mut passed = 0;
        for n in 1..=10u8 {
            let mut out = Vec::new();
            inbox.handle(&play, from([10, 0, 0, n]), now, &mut out);
            passed += out.len();
        }
        assert_eq!(passed, 4);
        assert!(inbox.limits.sources.len() <= 4);
        // Once their second is over, the old entries make room.
        let mut out = Vec::new();
        inbox.handle(&play, from([10, 0, 0, 99]), now + WINDOW, &mut out);
        assert_eq!(out.len(), 1);
        assert!(inbox.limits.sources.len() <= 4);
    }

    #[test]
    fn allowed_senders_filter_by_source_address() {
        let allowed = vec![Ipv4Addr::new(10, 0, 0, 5)];
        let mut inbox = Inbox::new(allowed, nobody());
        let play = packet("/cuebo/transport/play", vec![]);
        assert_eq!(handle(&mut inbox, &play, from([10, 0, 0, 5])).len(), 1);
        assert!(handle(&mut inbox, &play, from([10, 0, 0, 6])).is_empty());
        assert_eq!((inbox.received, inbox.dropped), (2, 1));
        // An empty list takes everyone.
        let mut open = Inbox::new(vec![], nobody());
        assert_eq!(handle(&mut open, &play, from([10, 0, 0, 6])).len(), 1);
    }

    #[test]
    fn a_packet_from_the_own_send_socket_is_ignored_and_not_counted() {
        let own: Own = Arc::new(|| vec![from([192, 168, 1, 5])]);
        let mut inbox = Inbox::new(vec![], own);
        let play = packet("/cuebo/transport/play", vec![]);
        assert!(handle(&mut inbox, &play, from([192, 168, 1, 5])).is_empty());
        assert_eq!((inbox.received, inbox.dropped), (0, 0));
        assert_eq!(handle(&mut inbox, &play, from([192, 168, 1, 6])).len(), 1);
    }

    #[test]
    fn the_own_socket_on_every_interface_is_known_by_its_port() {
        let own = [SocketAddr::from(([0, 0, 0, 0], 41_000))];
        let at = |ip: [u8; 4], port| SocketAddrV4::new(Ipv4Addr::from(ip), port);
        let local = || vec![Ipv4Addr::new(192, 168, 1, 5)];
        assert!(sent_by(&own, at([127, 0, 0, 1], 41_000), local));
        assert!(sent_by(&own, at([192, 168, 1, 5], 41_000), local));
        assert!(!sent_by(&own, at([192, 168, 1, 6], 41_000), local));
        assert!(!sent_by(&own, at([127, 0, 0, 1], 41_001), local));
    }

    fn silence() -> cuebo_engine::Loader {
        Arc::new(
            |_: &std::path::Path, _: &[u16], rate: u32, _: &AtomicBool| {
                let len = 10 * rate as usize;
                let media = cuebo_engine::Media {
                    sample_rate: rate,
                    left: vec![0.0; len].into_boxed_slice(),
                    right: vec![0.0; len].into_boxed_slice(),
                };
                let info = cuebo_engine::MediaInfo {
                    sample_rate: 48_000,
                    channels: 2,
                    frames: 480_000,
                };
                Ok((media, info))
            },
        )
    }

    #[test]
    fn what_cuebo_sends_to_the_port_it_listens_on_is_not_heard() {
        let shared = Arc::new(Shared::default());
        let listener = Listener::start(
            Ipv4Addr::LOCALHOST,
            0,
            vec![],
            Arc::new(own_send_addresses),
            Arc::clone(&shared),
        )
        .unwrap();
        let SocketAddr::V4(to) = listener.local else {
            panic!("not IPv4");
        };
        // Not bound to an interface: the socket is 0.0.0.0 and its packets come from 127.0.0.1.
        let engine = cuebo_engine::Engine::start_with(silence(), |_| {});
        let destination = cuebo_engine::OscDestination {
            target: to,
            interface: None,
            offset_ms: 0,
        };
        engine.set_osc(true, false, vec![destination]);
        let mut bytes = Vec::new();
        encode(
            &Message {
                address: "/cuebo/transport/play".into(),
                args: vec![],
            },
            &mut bytes,
        )
        .unwrap();
        let events = (1..=5)
            .map(|k| cuebo_engine::OscEvent {
                sample: 2_400 * k,
                dest: 0,
                bytes: bytes.clone(),
            })
            .collect();
        engine.set_osc_events("a", events);
        engine.load(
            1,
            Some(cuebo_engine::TrackSpec {
                id: "a".into(),
                media: Some("a.wav".into()),
                sample_rate: 48_000,
                frames: 480_000,
                pre_roll_samples: 0,
                rate: timecode::FrameRate::F30,
                offset_frames: 0,
                ltc_channels: vec![],
                main_gain_db: 0.0,
                aux: [None, None],
            }),
        );
        engine.play(2);
        let until = Instant::now() + WAIT;
        while engine.status().osc.first().map_or(0, |out| out.sent) < 5 {
            assert!(Instant::now() < until, "{:?}", engine.status().osc);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(own_send_addresses()
            .iter()
            .any(|own| own.ip().is_unspecified()));
        let theirs = UdpSocket::bind("127.0.0.1:0").unwrap();
        theirs.send_to(&bytes, to).unwrap();
        let until = Instant::now() + WAIT;
        while lock(&shared.status).received < 1 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(200));
        // Only theirs: Cuebo's five were dropped without being counted.
        let status = lock(&shared.status).clone();
        assert_eq!((status.received, status.dropped), (1, 0), "{status:?}");
        drop(engine);
        listener.stop();
    }

    #[test]
    fn the_loop_state_cuebo_sends_to_its_own_port_is_not_heard() {
        let shared = Arc::new(Shared::default());
        let listener = Listener::start(
            Ipv4Addr::LOCALHOST,
            0,
            vec![],
            Arc::new(own_send_addresses),
            Arc::clone(&shared),
        )
        .unwrap();
        let SocketAddr::V4(to) = listener.local else {
            panic!("not IPv4");
        };
        let engine = cuebo_engine::Engine::start_with(silence(), |_| {});
        let destination = cuebo_engine::OscDestination {
            target: to,
            interface: None,
            offset_ms: 0,
        };
        engine.set_osc(true, false, vec![destination]);
        let mut bytes = Vec::new();
        let state = Message {
            address: "/cuebo/abloop/state".into(),
            args: vec![Arg::Int(1), Arg::Float(1.0), Arg::Float(2.0)],
        };
        encode(&state, &mut bytes).unwrap();
        engine.set_osc_state(Some(bytes));
        let until = Instant::now() + WAIT;
        while engine.status().osc.first().map_or(0, |out| out.sent) < 1 {
            assert!(Instant::now() < until, "{:?}", engine.status().osc);
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(200));
        let status = lock(&shared.status).clone();
        assert_eq!((status.received, status.dropped), (0, 0), "{status:?}");
        drop(engine);
        listener.stop();
    }

    fn version() -> Message {
        Message {
            address: "/cuebo/system/version".into(),
            args: vec![Arg::Str(env!("CARGO_PKG_VERSION").into())],
        }
    }

    #[test]
    fn ping_and_version_are_answered_and_not_passed_on() {
        let mut inbox = Inbox::new(vec![], nobody());
        let source = from([10, 0, 0, 1]);
        assert!(handle(&mut inbox, &packet("/cuebo/system/ping", vec![]), source).is_empty());
        assert_eq!(inbox.last, Some("ping"));
        // Like the other commands without an argument, ping ignores one.
        let with = packet("/cuebo/system/ping", vec![Arg::Int(7)]);
        assert!(handle(&mut inbox, &with, source).is_empty());
        let asked = packet("/cuebo/system/version", vec![]);
        assert!(handle(&mut inbox, &asked, source).is_empty());
        assert_eq!(inbox.last, Some("version"));
        let pong = Message {
            address: "/cuebo/system/pong".into(),
            args: vec![],
        };
        assert_eq!(inbox.replies, [pong.clone(), pong, version()]);
        assert_eq!((inbox.received, inbox.dropped), (3, 0));
    }

    #[test]
    fn a_version_that_carries_an_argument_is_an_answer_and_gets_none() {
        let mut inbox = Inbox::new(vec![], nobody());
        let mut answer = Vec::new();
        encode(&version(), &mut answer).unwrap();
        assert!(handle(&mut inbox, &answer, from([10, 0, 0, 1])).is_empty());
        assert!(inbox.replies.is_empty());
        assert_eq!((inbox.received, inbox.dropped), (1, 1));
        let pong = packet("/cuebo/system/pong", vec![]);
        assert!(handle(&mut inbox, &pong, from([10, 0, 0, 1])).is_empty());
        assert!(inbox.replies.is_empty());
    }

    #[test]
    fn pings_over_fifty_a_second_and_pings_not_allowed_get_no_answer() {
        let mut inbox = Inbox::new(vec![Ipv4Addr::new(10, 0, 0, 1)], nobody());
        let now = Instant::now();
        let ping = packet("/cuebo/system/ping", vec![]);
        for _ in 0..80 {
            inbox.handle(&ping, from([10, 0, 0, 1]), now, &mut Vec::new());
        }
        assert_eq!(inbox.replies.len(), 50);
        inbox.handle(&ping, from([10, 0, 0, 2]), now, &mut Vec::new());
        assert_eq!(inbox.replies.len(), 50);
        assert_eq!((inbox.received, inbox.dropped), (81, 31));
        let own: Own = Arc::new(|| vec![from([10, 0, 0, 1])]);
        let mut inbox = Inbox::new(vec![], own);
        inbox.handle(&ping, from([10, 0, 0, 1]), now, &mut Vec::new());
        assert!(inbox.replies.is_empty());
    }

    #[test]
    fn a_group_broadcast_or_port_0_sender_gets_no_answer() {
        let ping = packet("/cuebo/system/ping", vec![]);
        let mut inbox = Inbox::new(vec![], nobody());
        inbox.broadcasts = Broadcasts::new(|| vec![Ipv4Addr::new(192, 168, 1, 255)]);
        for source in [
            from([224, 0, 0, 1]),
            from([239, 255, 0, 9]),
            from([255, 255, 255, 255]),
            from([192, 168, 1, 255]),
            from([0, 0, 0, 0]),
            SocketAddr::from(([10, 0, 0, 1], 0)),
        ] {
            assert!(handle(&mut inbox, &ping, source).is_empty());
            assert!(inbox.replies.is_empty(), "{source}");
        }
        assert_eq!((inbox.received, inbox.dropped), (6, 6));
        handle(&mut inbox, &ping, from([192, 168, 1, 20]));
        assert_eq!(inbox.replies.len(), 1);
    }

    static BROADCAST_READS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    fn counted_broadcasts() -> Vec<Ipv4Addr> {
        BROADCAST_READS.fetch_add(1, Ordering::Relaxed);
        vec![Ipv4Addr::new(192, 168, 1, 255)]
    }

    #[test]
    fn a_flood_of_pings_reads_the_broadcast_addresses_once_a_second() {
        let ping = packet("/cuebo/system/ping", vec![]);
        let mut inbox = Inbox::new(vec![], nobody());
        inbox.broadcasts = Broadcasts::new(counted_broadcasts);
        let now = Instant::now();
        for source in 1..=40 {
            inbox.handle(&ping, from([10, 0, 0, source]), now, &mut Vec::new());
        }
        assert_eq!(inbox.replies.len(), 40);
        assert_eq!(BROADCAST_READS.load(Ordering::Relaxed), 1);
        let later = now + Duration::from_millis(999);
        inbox.handle(&ping, from([10, 0, 0, 1]), later, &mut Vec::new());
        assert_eq!(BROADCAST_READS.load(Ordering::Relaxed), 1);
        // An interface that came up meanwhile is seen within a second.
        inbox.handle(
            &ping,
            from([10, 0, 0, 1]),
            now + Duration::from_secs(1),
            &mut Vec::new(),
        );
        assert_eq!(BROADCAST_READS.load(Ordering::Relaxed), 2);
        inbox.handle(
            &ping,
            from([192, 168, 1, 255]),
            now + Duration::from_secs(1),
            &mut Vec::new(),
        );
        assert_eq!(inbox.replies.len(), 42);
    }

    #[test]
    fn a_bundle_of_questions_gets_one_answer_and_its_commands_still_pass() {
        let ping = packet("/cuebo/system/ping", vec![]);
        let version = packet("/cuebo/system/version", vec![]);
        let play = packet("/cuebo/transport/play", vec![]);
        let mut bundle = b"#bundle\0".to_vec();
        bundle.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
        for element in [&ping, &play, &ping, &version] {
            bundle.extend_from_slice(&(element.len() as u32).to_be_bytes());
            bundle.extend_from_slice(element);
        }
        let mut inbox = Inbox::new(vec![], nobody());
        let commands = handle(&mut inbox, &bundle, from([10, 0, 0, 1]));
        assert_eq!(commands.len(), 1);
        assert_eq!(inbox.replies.len(), 1);
        assert_eq!(inbox.replies[0].address, "/cuebo/system/pong");
        assert_eq!((inbox.received, inbox.dropped), (4, 2));
        // The next packet is asked anew.
        handle(&mut inbox, &version, from([10, 0, 0, 1]));
        assert_eq!(inbox.replies.len(), 2);
    }

    #[test]
    fn the_answer_goes_from_the_listening_socket_to_the_port_that_asked() {
        let (listener, rx, _shared) = listen_on_loopback(vec![]);
        let asker = UdpSocket::bind("127.0.0.1:0").unwrap();
        asker.set_read_timeout(Some(WAIT)).unwrap();
        let mut buffer = [0u8; MAX_PACKET];
        for (question, answer) in [
            ("/cuebo/system/ping", "/cuebo/system/pong"),
            ("/cuebo/system/version", "/cuebo/system/version"),
        ] {
            asker
                .send_to(&packet(question, vec![]), listener.local)
                .unwrap();
            let (length, came_from) = asker.recv_from(&mut buffer).expect(question);
            assert_eq!(came_from, listener.local);
            let messages = decode(&buffer[..length]).unwrap();
            assert_eq!(messages.len(), 1);
            assert_eq!(messages[0].address, answer);
        }
        assert!(rx.try_recv().is_err());
        listener.stop();
    }

    #[test]
    fn a_sender_that_is_not_allowed_gets_no_answer_through_a_real_socket() {
        let (listener, _rx, shared) = listen_on_loopback(vec![Ipv4Addr::new(10, 9, 9, 9)]);
        let asker = UdpSocket::bind("127.0.0.1:0").unwrap();
        asker
            .set_read_timeout(Some(Duration::from_millis(300)))
            .unwrap();
        asker
            .send_to(&packet("/cuebo/system/ping", vec![]), listener.local)
            .unwrap();
        let mut buffer = [0u8; MAX_PACKET];
        assert!(asker.recv_from(&mut buffer).is_err());
        let until = Instant::now() + WAIT;
        while lock(&shared.status).dropped < 1 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(lock(&shared.status).dropped, 1);
        listener.stop();
    }

    #[test]
    fn a_bundle_gives_each_of_its_commands() {
        // "#bundle", a time tag, then two elements each led by its size.
        let first = packet("/cuebo/transport/play", vec![]);
        let second = packet("/cuebo/cue/next", vec![]);
        let mut bundle = b"#bundle\0".to_vec();
        bundle.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
        for element in [&first, &second] {
            bundle.extend_from_slice(&(element.len() as u32).to_be_bytes());
            bundle.extend_from_slice(element);
        }
        let mut inbox = Inbox::new(vec![], nobody());
        let commands = handle(&mut inbox, &bundle, from([10, 0, 0, 1]));
        let names: Vec<_> = commands.iter().map(|c| c.command).collect();
        assert_eq!(names, ["play", "cueNext"]);
    }

    fn listen_on_loopback(
        allowed: Vec<Ipv4Addr>,
    ) -> (Listener, mpsc::Receiver<Command>, Arc<Shared>) {
        let shared = Arc::new(Shared::default());
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let _ = shared.on_command.set(Box::new(move |command| {
            let _ = lock(&tx).send(command);
        }));
        let listener = Listener::start(
            Ipv4Addr::LOCALHOST,
            0,
            allowed,
            nobody(),
            Arc::clone(&shared),
        )
        .unwrap();
        (listener, rx, shared)
    }

    /// Each sender waits as the listener does and so wakes with it: with a read timeout, Windows
    /// loses about 1 packet in 30 then.
    #[test]
    fn a_command_that_comes_as_a_wait_ends_is_heard() {
        const SENT: usize = 40;
        let inputs: Vec<_> = (0..8)
            .map(|_| {
                let (listener, rx, _) = listen_on_loopback(vec![]);
                let to = listener.local;
                let sending = std::thread::spawn(move || {
                    let from = UdpSocket::bind("127.0.0.1:0").unwrap();
                    from.set_read_timeout(Some(POLL)).unwrap();
                    let play = packet("/cuebo/transport/play", vec![]);
                    for _ in 0..SENT {
                        let _ = from.recv_from(&mut [0]);
                        from.send_to(&play, to).unwrap();
                    }
                });
                (listener, rx, sending)
            })
            .collect();
        let heard: Vec<usize> = inputs
            .into_iter()
            .map(|(listener, rx, sending)| {
                sending.join().unwrap();
                let next = || rx.recv_timeout(Duration::from_secs(1)).ok();
                let heard = std::iter::from_fn(next).take(SENT).count();
                listener.stop();
                heard
            })
            .collect();
        assert_eq!(heard, [SENT; 8]);
    }

    #[test]
    fn a_stopped_listener_frees_its_port_at_once() {
        let (listener, _rx, _) = listen_on_loopback(vec![]);
        let port = listener.local.port();
        listener.stop();
        for _ in 0..20 {
            let shared = Arc::new(Shared::default());
            let again = Listener::start(Ipv4Addr::LOCALHOST, port, vec![], nobody(), shared);
            again.unwrap().stop();
        }
    }

    /// The system tells of a burst once: left for the next wait, each packet would take a POLL.
    #[test]
    fn a_burst_is_heard_whole_and_without_waiting() {
        const SENT: usize = 40;
        let (listener, rx, _) = listen_on_loopback(vec![]);
        let from = UdpSocket::bind("127.0.0.1:0").unwrap();
        let play = packet("/cuebo/transport/play", vec![]);
        for _ in 0..3 {
            // Past the rate limit's window, and long enough for the listener to be waiting.
            std::thread::sleep(WINDOW + POLL);
            let start = Instant::now();
            for _ in 0..SENT {
                from.send_to(&play, listener.local).unwrap();
            }
            for _ in 0..SENT {
                rx.recv_timeout(WAIT).unwrap();
            }
            let took = start.elapsed();
            assert!(took < POLL * (SENT as u32 / 2), "{took:?}");
        }
        listener.stop();
    }

    #[test]
    fn a_flood_neither_hides_the_counts_nor_keeps_the_listener_from_stopping() {
        let (listener, _rx, shared) = listen_on_loopback(vec![]);
        let to = listener.local;
        let done = Arc::new(AtomicBool::new(false));
        let flooding = {
            let done = Arc::clone(&done);
            std::thread::spawn(move || {
                let from = UdpSocket::bind("127.0.0.1:0").unwrap();
                let play = packet("/cuebo/transport/play", vec![]);
                while !done.load(Ordering::Relaxed) {
                    for _ in 0..20 {
                        let _ = from.send_to(&play, to);
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            })
        };
        let received = || lock(&shared.status).received;
        let until = Instant::now() + WAIT;
        let mut shown = Vec::new();
        while shown.len() < 3 {
            assert!(Instant::now() < until, "{shown:?}");
            let now = received();
            if now > shown.last().copied().unwrap_or(0) {
                shown.push(now);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let start = Instant::now();
        listener.stop();
        let took = start.elapsed();
        done.store(true, Ordering::Relaxed);
        flooding.join().unwrap();
        assert!(took < Duration::from_secs(2), "{took:?}");
    }

    /// Windows gives the listener an error for each answer that found the asker's port closed.
    #[test]
    fn an_asker_that_is_gone_does_not_keep_the_next_command_out() {
        let (listener, rx, _) = listen_on_loopback(vec![]);
        for _ in 0..5 {
            let asker = UdpSocket::bind("127.0.0.1:0").unwrap();
            let ping = packet("/cuebo/system/ping", vec![]);
            asker.send_to(&ping, listener.local).unwrap();
        }
        let from = UdpSocket::bind("127.0.0.1:0").unwrap();
        let play = packet("/cuebo/transport/play", vec![]);
        from.send_to(&play, listener.local).unwrap();
        assert_eq!(rx.recv_timeout(WAIT).unwrap().command, "play");
        listener.stop();
    }

    #[test]
    fn every_command_of_the_table_arrives_through_a_real_socket() {
        let (listener, rx, _shared) = listen_on_loopback(vec![]);
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        // The sender is one source, so the table is sent in turns of fewer than 50.
        for (address, args, expected) in table() {
            sender
                .send_to(&packet(address, args), listener.local)
                .unwrap();
            let command = rx.recv_timeout(WAIT).expect(address);
            assert_eq!(serde_json::to_value(&command).unwrap(), expected);
        }
        listener.stop();
    }

    #[test]
    fn a_sender_that_is_not_allowed_is_counted_and_not_heard() {
        let allowed = vec![Ipv4Addr::new(10, 9, 9, 9)];
        let (listener, rx, shared) = listen_on_loopback(allowed);
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        sender
            .send_to(&packet("/cuebo/transport/play", vec![]), listener.local)
            .unwrap();
        let until = Instant::now() + WAIT;
        loop {
            // Counted in the thread's own tally, which reaches the status after a moment.
            if lock(&shared.status).dropped == 1 || Instant::now() > until {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(lock(&shared.status).dropped, 1);
        assert!(rx.try_recv().is_err());
        listener.stop();
    }

    fn loopback(port: u16) -> OscListen {
        OscListen {
            enabled: true,
            interface: None,
            port,
            allowed: vec![],
        }
    }

    #[test]
    fn a_port_that_is_held_is_reported_as_in_use() {
        let held = UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = held.local_addr().unwrap().port();
        let osc = OscIn::default();
        osc.apply(&loopback(port), &no_interfaces);
        let status = osc.status();
        assert_eq!(status.state, "failed");
        assert_eq!(status.problem, Some("portInUse"));
        // Once the port is free, saving the same settings again opens it.
        drop(held);
        osc.apply(&loopback(port), &no_interfaces);
        assert_eq!(osc.status().state, "listening");
        osc.stop();
    }

    #[test]
    fn an_interface_that_is_not_found_is_reported() {
        let osc = OscIn::default();
        let listen = OscListen {
            interface: Some("nowhere0".into()),
            ..loopback(0)
        };
        osc.apply(&listen, &no_interfaces);
        let status = osc.status();
        assert_eq!(status.state, "failed");
        assert_eq!(status.problem, Some("inputInterface"));
    }

    fn connected(allowed: &[&str]) -> (OscIn, mpsc::Receiver<Command>, u16) {
        let port = UdpSocket::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let osc = OscIn::default();
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        osc.connect(
            Box::new(move |command| {
                let _ = lock(&tx).send(command);
            }),
            Box::new(|| {}),
        );
        let listen = OscListen {
            allowed: allowed.iter().map(|one| one.to_string()).collect(),
            ..loopback(port)
        };
        osc.apply(&listen, &no_interfaces);
        (osc, rx, port)
    }

    fn play_from_loopback(port: u16) {
        UdpSocket::bind("127.0.0.1:0")
            .unwrap()
            .send_to(
                &packet("/cuebo/transport/play", vec![]),
                ("127.0.0.1", port),
            )
            .unwrap();
    }

    #[test]
    fn allowed_senders_none_of_which_can_be_read_keep_the_port_closed() {
        let (osc, _rx, port) = connected(&["console.local", "10.0.0"]);
        let status = osc.status();
        assert_eq!(status.state, "failed");
        assert_eq!(status.problem, Some("allowedSenders"));
        assert!(UdpSocket::bind(("127.0.0.1", port)).is_ok());
        // Blank entries typed into the file are not an empty list either.
        let (blank, _rx, _port) = connected(&["", " "]);
        assert_eq!(blank.status().problem, Some("allowedSenders"));
        // Once an address is there, applying the settings opens the port.
        let fixed = OscListen {
            allowed: vec!["127.0.0.1".into()],
            ..loopback(port)
        };
        osc.apply(&fixed, &no_interfaces);
        assert_eq!(osc.status().state, "listening");
        osc.stop();
    }

    #[test]
    fn no_allowed_senders_hears_every_sender() {
        let (osc, rx, port) = connected(&[]);
        assert_eq!(osc.status().state, "listening");
        play_from_loopback(port);
        assert!(rx.recv_timeout(WAIT).is_ok());
        osc.stop();
    }

    #[test]
    fn of_allowed_senders_only_those_that_can_be_read_are_heard() {
        let (osc, rx, port) = connected(&["10.9.9.9", "console.local"]);
        assert_eq!(osc.status().state, "listening");
        play_from_loopback(port);
        let until = Instant::now() + WAIT;
        while osc.status().dropped == 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(osc.status().dropped, 1);
        assert!(rx.try_recv().is_err());
        osc.stop();
    }

    #[test]
    fn a_changed_port_or_listening_off_closes_the_old_socket() {
        let probe = UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        let osc = OscIn::default();
        osc.apply(&loopback(port), &no_interfaces);
        assert_eq!(osc.status().state, "listening");
        // Still held by the listener.
        assert!(UdpSocket::bind(("127.0.0.1", port)).is_err());
        let off = OscListen {
            enabled: false,
            ..loopback(port)
        };
        osc.apply(&off, &no_interfaces);
        assert_eq!(osc.status(), InStatus::default());
        assert!(UdpSocket::bind(("127.0.0.1", port)).is_ok());
    }

    #[test]
    fn the_status_has_the_shape_of_the_interface() {
        let osc = OscIn::default();
        assert_eq!(
            serde_json::to_value(osc.payload()).unwrap(),
            json!({
                "out": [],
                "in": {
                    "state": "off",
                    "problem": null,
                    "received": 0,
                    "dropped": 0,
                    "lastCommand": null
                }
            })
        );
    }
}
