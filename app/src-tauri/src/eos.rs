//! Sending cues to ETC Eos: OSC 1.1 over TCP (port 3037), each packet SLIP-framed.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use cuebo_osc::{decode, encode, slip_encode, Arg, Message, SlipDecoder};
use serde::{Deserialize, Serialize};

use crate::commands::CommandError;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const LIVE_WAIT: Duration = Duration::from_secs(2);
/// Eos answers each command at once; this long with nothing heard ends the send.
const QUIET: Duration = Duration::from_millis(300);
const REPLY_LIMIT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(5);

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct EosMessage {
    pub address: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EosReport {
    pub sent: usize,
    /// Command-line replies from Eos that say "Error" or carry a code other than 0.
    pub errors: Vec<String>,
    /// False when the wait for replies ran out, so some may not have been read.
    pub complete: bool,
}

#[tauri::command(async)]
pub fn eos_send(
    host: String,
    port: u16,
    messages: Vec<EosMessage>,
) -> Result<EosReport, CommandError> {
    send(&host, port, &messages)
}

/// A SLIP-framed OSC packet; built before connecting so bad input fails with nothing sent.
fn frame(address: &str, arg: Arg, out: &mut Vec<u8>) -> Result<(), CommandError> {
    let mut packet = Vec::new();
    let message = Message {
        address: address.into(),
        args: vec![arg],
    };
    encode(&message, &mut packet)
        .map_err(|e| CommandError::new("invalid", format!("{address}: {e:?}")))?;
    slip_encode(&packet, out);
    Ok(())
}

/// Runs `read` on the stream made nonblocking, and makes it blocking again for the writes.
/// Not a read timeout: on Windows a reply that comes just as that timeout ends can be lost.
fn nonblocking<T>(
    stream: &mut TcpStream,
    read: impl FnOnce(&mut TcpStream) -> std::io::Result<T>,
) -> std::io::Result<T> {
    stream.set_nonblocking(true)?;
    let result = read(stream);
    stream.set_nonblocking(false)?;
    result
}

/// Reads replies into `heard` until `until` says stop or `limit` passes; also, with
/// `quiet_ends`, once nothing comes for `QUIET`. False when `limit` ran out.
fn read_replies(
    stream: &mut TcpStream,
    decoder: &mut SlipDecoder,
    heard: &mut Vec<Message>,
    limit: Duration,
    quiet_ends: bool,
    mut until: impl FnMut(&Message) -> bool,
) -> Result<bool, CommandError> {
    let deadline = Instant::now() + limit;
    let mut last_heard = Instant::now();
    let mut buf = [0; 4096];
    nonblocking(stream, |stream| {
        while Instant::now() < deadline {
            match stream.read(&mut buf) {
                Ok(0) => return Ok(true),
                Ok(n) => {
                    last_heard = Instant::now();
                    let start = heard.len();
                    feed(decoder, &buf[..n], heard);
                    if heard[start..].iter().any(&mut until) {
                        return Ok(true);
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    if quiet_ends && last_heard.elapsed() >= QUIET {
                        return Ok(true);
                    }
                    std::thread::sleep(POLL);
                }
                Err(e) => return Err(e),
            }
        }
        Ok(false)
    })
    .map_err(|e| CommandError::new("io", e))
}

fn feed(decoder: &mut SlipDecoder, bytes: &[u8], heard: &mut Vec<Message>) {
    for packet in decoder.push(bytes) {
        heard.extend(decode(&packet).unwrap_or_default());
    }
}

/// Whatever replies are waiting, without blocking: Eos answers as it reads, and if those answers
/// are left unread it stops reading.
fn drain_ready(
    stream: &mut TcpStream,
    decoder: &mut SlipDecoder,
    heard: &mut Vec<Message>,
) -> std::io::Result<()> {
    let mut buf = [0; 4096];
    nonblocking(stream, |stream| loop {
        match stream.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => feed(decoder, &buf[..n], heard),
            Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(()),
            Err(e) => return Err(e),
        }
    })
}

fn text_of(message: &Message) -> Option<&str> {
    message.args.iter().find_map(|arg| match arg {
        Arg::Str(text) => Some(text.as_str()),
        _ => None,
    })
}

/// An `/eos/out/cmd` reply that reports a problem: its text says "Error", or the code after the
/// text is not 0. The code is shown in brackets after the text.
fn refusal(message: &Message) -> Option<String> {
    let text = text_of(message).unwrap_or("");
    let code = message.args.iter().find_map(|arg| match arg {
        Arg::Int(code) => Some(*code),
        _ => None,
    });
    match code {
        Some(code) if code != 0 => Some(format!("{text}({code})")),
        _ if text.contains("Error") => Some(text.to_string()),
        _ => None,
    }
}

// Every address in turn: Nomad listens on IPv4 only, and Windows resolves localhost to ::1 first.
fn connect(host: &str, port: u16) -> std::io::Result<TcpStream> {
    let mut last = std::io::Error::from(ErrorKind::NotFound);
    for address in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
            Ok(stream) => return Ok(stream),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn send(host: &str, port: u16, messages: &[EosMessage]) -> Result<EosReport, CommandError> {
    let mut live = Vec::new();
    frame("/eos/key/live", Arg::Float(1.0), &mut live)?;
    frame("/eos/key/live", Arg::Float(0.0), &mut live)?;
    let mut frames = Vec::with_capacity(messages.len());
    for message in messages {
        let mut framed = Vec::new();
        frame(
            &message.address,
            Arg::Str(message.text.clone()),
            &mut framed,
        )?;
        frames.push(framed);
    }

    let unreachable = |e: std::io::Error| CommandError::new("unreachable", e.to_string());
    let mut stream = connect(host, port).map_err(unreachable)?;
    stream
        .set_write_timeout(Some(CONNECT_TIMEOUT))
        .map_err(|e| CommandError::new("io", e))?;
    let io = |e: std::io::Error| CommandError::new("io", e);
    let mut decoder = SlipDecoder::default();

    // In Blind, Eos would read the commands as edits to the event list on screen.
    stream.write_all(&live).map_err(io)?;
    // An older command line may come first, so the wait is for a Live one.
    let is_cmd = |m: &Message| m.address == "/eos/out/cmd";
    let mut heard = Vec::new();
    let waited = read_replies(
        &mut stream,
        &mut decoder,
        &mut heard,
        LIVE_WAIT,
        false,
        |m| is_cmd(m) && text_of(m).is_some_and(|t| t.starts_with("LIVE:")),
    );
    // Silent, closed or reset before any command line: something else holds the port.
    let Some(last) = heard.iter().rev().find(|m| is_cmd(m)) else {
        return Err(CommandError::new(
            "noReply",
            format!("{host}:{port} sent no command line"),
        ));
    };
    waited?;
    let mode = text_of(last).unwrap_or("");
    if !mode.starts_with("LIVE:") {
        return Err(CommandError::new(
            "notLive",
            format!("Eos is not in Live: {mode:?}"),
        ));
    }

    heard.clear();
    for framed in &frames {
        stream.write_all(framed).map_err(io)?;
        drain_ready(&mut stream, &mut decoder, &mut heard).map_err(io)?;
    }
    // shortcut: a fixed window, so a very long list to a slow console may come back incomplete;
    // scale it with the message count if part 2 sees that.
    let complete = read_replies(
        &mut stream,
        &mut decoder,
        &mut heard,
        REPLY_LIMIT,
        true,
        |_| false,
    )?;
    let errors = heard
        .iter()
        .filter(|m| is_cmd(m))
        .filter_map(refusal)
        .collect();
    Ok(EosReport {
        sent: messages.len(),
        errors,
        complete,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::thread;

    fn reply(stream: &mut TcpStream, text: &str, code: i32) {
        let mut packet = Vec::new();
        let message = Message {
            address: "/eos/out/cmd".into(),
            args: vec![Arg::Str(text.into()), Arg::Int(code)],
        };
        encode(&message, &mut packet).unwrap();
        let mut framed = Vec::new();
        slip_encode(&packet, &mut framed);
        stream.write_all(&framed).unwrap();
    }

    /// An Eos stand-in: answers the Live key with `mode`, a command holding "bad" with an error,
    /// and hands back every message it read once the sender hangs up.
    fn fake_eos(mode: &'static str) -> (u16, mpsc::Receiver<Vec<Message>>) {
        fake_eos_after(mode, Duration::ZERO)
    }

    fn fake_eos_after(mode: &'static str, delay: Duration) -> (u16, mpsc::Receiver<Vec<Message>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (done, heard) = mpsc::channel();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut decoder = SlipDecoder::default();
            let mut got = Vec::new();
            let mut buf = [0; 4096];
            loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                for packet in decoder.push(&buf[..n]) {
                    for message in decode(&packet).unwrap() {
                        if message.address == "/eos/key/live" && message.args == [Arg::Float(0.0)] {
                            thread::sleep(delay);
                            reply(&mut stream, mode, 0);
                        }
                        if let [Arg::Str(text)] = &message.args[..] {
                            match text.as_str() {
                                "bad #" => reply(&mut stream, "LIVE: Error: Syntax Error", 0),
                                "refused #" => reply(&mut stream, "LIVE: Event 9 / ", 2),
                                _ => reply(&mut stream, "LIVE: ", 0),
                            }
                        }
                        got.push(message);
                    }
                }
            }
            done.send(got).unwrap();
        });
        (port, heard)
    }

    fn message(address: &str, text: &str) -> EosMessage {
        EosMessage {
            address: address.into(),
            text: text.into(),
        }
    }

    fn connected() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let ours = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        (ours, listener.accept().unwrap().0)
    }

    /// Long enough that only a failing test waits it out.
    const LONG: Duration = Duration::from_secs(10);

    #[test]
    fn silence_ends_the_wait_after_the_quiet_time() {
        let (mut ours, _eos) = connected();
        let mut decoder = SlipDecoder::default();
        let start = Instant::now();
        let ended = read_replies(&mut ours, &mut decoder, &mut Vec::new(), LONG, true, |_| {
            false
        });
        assert!(ended.unwrap());
        let took = start.elapsed();
        assert!(took >= QUIET && took < LONG / 2, "{took:?}");
    }

    /// A machine that stalls between two pieces makes a real silence: then it is tried again.
    #[test]
    fn replies_that_come_in_pieces_are_read_whole() {
        let mut packet = Vec::new();
        let answer = Message {
            address: "/eos/out/cmd".into(),
            args: vec![Arg::Str("LIVE: Event 1".into()), Arg::Int(0)],
        };
        encode(&answer, &mut packet).unwrap();
        let mut framed = Vec::new();
        slip_encode(&packet, &mut framed);
        for _ in 0..5 {
            let (mut ours, mut eos) = connected();
            let framed = framed.clone();
            let mut last = Instant::now();
            let sending = thread::spawn(move || {
                let mut longest = Duration::ZERO;
                // In all longer than the quiet time, each gap far shorter.
                for piece in framed.chunks(framed.len().div_ceil(10)) {
                    thread::sleep(QUIET / 6);
                    eos.write_all(piece).unwrap();
                    longest = longest.max(last.elapsed());
                    last = Instant::now();
                }
                (eos, longest)
            });
            let mut heard = Vec::new();
            let mut decoder = SlipDecoder::default();
            let ended = read_replies(&mut ours, &mut decoder, &mut heard, LONG, true, |_| false);
            let (_eos, longest) = sending.join().unwrap();
            if longest < QUIET / 2 {
                assert!(ended.unwrap());
                assert_eq!(heard, [answer]);
                return;
            }
        }
        println!("replies in pieces not checked: the machine stalled in every run");
    }

    /// More than the buffers hold, to a console slow to read: only a blocking socket sends it all.
    #[test]
    fn a_long_write_goes_through_after_every_way_a_read_ends() {
        const SENT: usize = 8 << 20;
        for (limit, quiet_ends, answered) in [
            (LONG, true, false),
            (QUIET / 3, false, false),
            (LONG, false, true),
        ] {
            let (mut ours, mut eos) = connected();
            if answered {
                reply(&mut eos, "LIVE: ", 0);
            }
            let mut decoder = SlipDecoder::default();
            let mut heard = Vec::new();
            let ended = read_replies(
                &mut ours,
                &mut decoder,
                &mut heard,
                limit,
                quiet_ends,
                |_| true,
            );
            assert_eq!(ended.unwrap(), quiet_ends || answered);
            drain_ready(&mut ours, &mut decoder, &mut heard).unwrap();
            let reading = thread::spawn(move || {
                thread::sleep(Duration::from_millis(200));
                let mut got = Vec::new();
                eos.read_to_end(&mut got).unwrap();
                got.len()
            });
            // In pieces: Windows takes one long write whole, even on a nonblocking socket.
            for piece in vec![1; SENT].chunks(4096) {
                ours.write_all(piece).unwrap();
            }
            drop(ours);
            assert_eq!(reading.join().unwrap(), SENT);
        }
    }

    #[test]
    fn presses_live_then_sends_each_message_in_order() {
        let (port, heard) = fake_eos("LIVE: ");
        let messages = [
            message("/eos/newcmd", "Event 1 / #"),
            message("/eos/set/event/1/1/label", "Mở đầu"),
        ];
        let report = send("127.0.0.1", port, &messages).unwrap();
        assert_eq!(
            report,
            EosReport {
                sent: 2,
                errors: vec![],
                complete: true,
            }
        );
        let got = heard.recv_timeout(Duration::from_secs(5)).unwrap();
        let live = |v: f32| Message {
            address: "/eos/key/live".into(),
            args: vec![Arg::Float(v)],
        };
        let text = |m: &EosMessage| Message {
            address: m.address.clone(),
            args: vec![Arg::Str(m.text.clone())],
        };
        assert_eq!(
            got,
            [live(1.0), live(0.0), text(&messages[0]), text(&messages[1])]
        );
    }

    #[test]
    fn localhost_reaches_a_console_listening_on_ipv4_only() {
        let (port, _heard) = fake_eos("LIVE: ");
        let report = send("localhost", port, &[message("/eos/newcmd", "Event 1 / #")]).unwrap();
        assert_eq!(report.sent, 1);
    }

    #[test]
    fn waits_past_a_quiet_gap_for_live() {
        let (port, _heard) = fake_eos_after("LIVE: ", QUIET * 2);
        assert!(send("127.0.0.1", port, &[message("/eos/newcmd", "Event 1 / #")]).is_ok());
    }

    #[test]
    fn an_error_text_or_a_nonzero_code_lands_in_errors() {
        let (port, _heard) = fake_eos("LIVE: ");
        let report = send(
            "127.0.0.1",
            port,
            &[
                message("/eos/newcmd", "Event 1 / #"),
                message("/eos/newcmd", "bad #"),
                message("/eos/newcmd", "refused #"),
            ],
        )
        .unwrap();
        assert_eq!(
            report.errors,
            ["LIVE: Error: Syntax Error", "LIVE: Event 9 / (2)"]
        );
    }

    #[test]
    fn stops_before_sending_when_eos_is_not_live() {
        let (port, heard) = fake_eos("BLIND: ");
        let error = send("127.0.0.1", port, &[message("/eos/newcmd", "Event 1 / #")]).unwrap_err();
        assert_eq!(error.code, "notLive");
        let got = heard.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(got.iter().all(|m| m.address == "/eos/key/live"));
    }

    /// Answers every command with a long line: a sender that reads nothing until the end fills
    /// both socket buffers, and then neither side moves.
    #[test]
    fn a_long_list_to_a_chatty_console_goes_through_whole() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (done, heard) = mpsc::channel();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut decoder = SlipDecoder::default();
            let mut count = 0;
            let mut buf = [0; 512];
            let long = format!("LIVE: {}", "x".repeat(240));
            while let Ok(n @ 1..) = stream.read(&mut buf) {
                for packet in decoder.push(&buf[..n]) {
                    let message = decode(&packet).unwrap().remove(0);
                    match &message.args[..] {
                        [Arg::Float(v)] if *v == 0.0 => reply(&mut stream, "LIVE: ", 0),
                        [Arg::Str(_)] => {
                            count += 1;
                            reply(&mut stream, &long, 0);
                        }
                        _ => {}
                    }
                }
            }
            done.send(count).unwrap();
        });
        // About 11 MB each way, past what the loopback buffers hold.
        let count = 40_000;
        let messages: Vec<EosMessage> = (0..count)
            .map(|i| message("/eos/newcmd", &format!("{i} {}", "y".repeat(240))))
            .collect();
        let report = send("127.0.0.1", port, &messages).unwrap();
        assert_eq!((report.sent, report.complete), (count, true));
        assert_eq!(heard.recv_timeout(Duration::from_secs(30)).unwrap(), count);
    }

    #[test]
    fn a_peer_that_closes_without_a_word_is_no_reply_not_blind() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || drop(listener.accept().unwrap()));
        let error = send("127.0.0.1", port, &[message("/eos/newcmd", "Event 1 / #")]).unwrap_err();
        assert_eq!(error.code, "noReply");
    }

    #[test]
    fn a_closed_port_is_unreachable() {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let error = send("127.0.0.1", port, &[]).unwrap_err();
        assert_eq!(error.code, "unreachable");
    }
}
