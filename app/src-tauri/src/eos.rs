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

/// Each reply until `until` says stop or `limit` passes; also, with `quiet_ends`, once nothing
/// comes for `QUIET`.
fn read_replies(
    stream: &mut TcpStream,
    decoder: &mut SlipDecoder,
    limit: Duration,
    quiet_ends: bool,
    mut until: impl FnMut(&Message) -> bool,
) -> Result<Vec<Message>, CommandError> {
    let deadline = Instant::now() + limit;
    let mut heard = Vec::new();
    let mut buf = [0; 4096];
    while Instant::now() < deadline {
        let n = match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                if quiet_ends {
                    break;
                }
                continue;
            }
            Err(e) => return Err(CommandError::new("io", e)),
        };
        for packet in decoder.push(&buf[..n]) {
            for message in decode(&packet).unwrap_or_default() {
                let stop = until(&message);
                heard.push(message);
                if stop {
                    return Ok(heard);
                }
            }
        }
    }
    Ok(heard)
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

fn send(host: &str, port: u16, messages: &[EosMessage]) -> Result<EosReport, CommandError> {
    let mut live = Vec::new();
    frame("/eos/key/live", Arg::Float(1.0), &mut live)?;
    frame("/eos/key/live", Arg::Float(0.0), &mut live)?;
    let mut body = Vec::new();
    for message in messages {
        frame(&message.address, Arg::Str(message.text.clone()), &mut body)?;
    }

    let unreachable =
        |e: std::io::Error| CommandError::new("unreachable", format!("{host}:{port}: {e}"));
    let address = (host, port)
        .to_socket_addrs()
        .map_err(unreachable)?
        .next()
        .ok_or_else(|| unreachable(ErrorKind::NotFound.into()))?;
    let mut stream = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).map_err(unreachable)?;
    stream
        .set_read_timeout(Some(QUIET))
        .map_err(|e| CommandError::new("io", e))?;
    stream
        .set_write_timeout(Some(CONNECT_TIMEOUT))
        .map_err(|e| CommandError::new("io", e))?;
    let io = |e: std::io::Error| CommandError::new("io", e);
    let mut decoder = SlipDecoder::default();

    // In Blind, Eos would read the commands as edits to the event list on screen.
    stream.write_all(&live).map_err(io)?;
    // An older command line may come first, so the wait is for a Live one.
    let is_cmd = |m: &Message| m.address == "/eos/out/cmd";
    let heard = read_replies(&mut stream, &mut decoder, LIVE_WAIT, false, |m| {
        is_cmd(m) && text_of(m).is_some_and(|t| t.starts_with("LIVE:"))
    })?;
    let mode = heard
        .iter()
        .rev()
        .find(|m| is_cmd(m))
        .and_then(text_of)
        .unwrap_or("");
    if !mode.starts_with("LIVE:") {
        return Err(CommandError::new(
            "notLive",
            format!("Eos is not in Live: {mode:?}"),
        ));
    }

    stream.write_all(&body).map_err(io)?;
    let errors = read_replies(&mut stream, &mut decoder, REPLY_LIMIT, true, |_| false)?
        .iter()
        .filter(|m| is_cmd(m))
        .filter_map(refusal)
        .collect();
    Ok(EosReport {
        sent: messages.len(),
        errors,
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
                errors: vec![]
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
