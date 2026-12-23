//! A minimal HTTP/1.1 server on 127.0.0.1 for the registered videos.
//!
//! Every request needs the random token in its path and `Host: 127.0.0.1:<port>`, so another
//! program cannot guess a URL and a web page cannot reach it through DNS rebinding.

use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use super::{Reply, VideoTable};
use crate::socket::nonblocking;

const MAX_HEAD_BYTES: usize = 8 * 1024;
const MAX_HEAD_LINES: usize = 64;
const COPY_CHUNK: usize = 64 * 1024;
/// Ranges asked one after another come within a few ms, so the wait starts with short sleeps.
const FIRST_POLLS: u32 = 10;
const FIRST_POLL: Duration = Duration::from_millis(1);
const POLL: Duration = Duration::from_millis(5);

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Connections open at once; one past it is closed unanswered.
    pub connections: usize,
    /// How long a connection may wait for a request, or for the window to take a part; also
    /// the time a whole request head may take once it began.
    pub idle: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connections: 16,
            idle: Duration::from_secs(15),
        }
    }
}

/// 128 bits from the system's random source.
fn new_token() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Listens on a free port of 127.0.0.1 and gives the origin, `http://127.0.0.1:<port>`.
pub fn start(table: VideoTable, limits: Limits) -> io::Result<String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    table.listen_at(port, &new_token()?);
    let host = Arc::new(format!("127.0.0.1:{port}"));
    let open = Arc::new(AtomicUsize::new(0));
    thread::Builder::new()
        .name("video-server".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                if open.fetch_add(1, Ordering::SeqCst) >= limits.connections {
                    open.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                let (table, host, held) = (table.clone(), host.clone(), open.clone());
                let spawned = thread::Builder::new()
                    .name("video-connection".into())
                    .spawn(move || {
                        let _ = serve_connection(&table, &host, stream, limits.idle);
                        held.fetch_sub(1, Ordering::SeqCst);
                    });
                if spawned.is_err() {
                    open.fetch_sub(1, Ordering::SeqCst);
                }
            }
        })?;
    Ok(format!("http://127.0.0.1:{port}"))
}

struct Head {
    method: String,
    target: String,
    keep_alive: bool,
    headers: Vec<(String, String)>,
}

impl Head {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(own, _)| own.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn count(&self, name: &str) -> usize {
        self.headers
            .iter()
            .filter(|(own, _)| own.eq_ignore_ascii_case(name))
            .count()
    }
}

fn bad(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why.to_string())
}

/// None when the connection closed before a request began.
fn read_head(reader: &mut impl BufRead) -> io::Result<Option<Head>> {
    let mut lines = Vec::new();
    let mut total = 0;
    loop {
        let mut line = String::new();
        let left = (MAX_HEAD_BYTES - total) as u64;
        let read = reader.by_ref().take(left).read_line(&mut line)?;
        if read == 0 {
            return if lines.is_empty() && total == 0 {
                Ok(None)
            } else {
                Err(bad("the request head ended early or is too long"))
            };
        }
        total += read;
        if !line.ends_with('\n') {
            return Err(bad("the request head is too long"));
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            if lines.is_empty() {
                continue;
            }
            break;
        }
        lines.push(line.to_string());
        if lines.len() > MAX_HEAD_LINES {
            return Err(bad("the request has too many headers"));
        }
    }
    let mut request = lines[0].split(' ');
    let (Some(method), Some(target), Some(version), None) = (
        request.next(),
        request.next(),
        request.next(),
        request.next(),
    ) else {
        return Err(bad("the request line does not read"));
    };
    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        return Err(bad("not HTTP/1"));
    }
    let mut headers = Vec::new();
    for line in &lines[1..] {
        let Some((name, value)) = line.split_once(':') else {
            return Err(bad("a header does not read"));
        };
        headers.push((name.trim().to_string(), value.trim().to_string()));
    }
    let mut head = Head {
        method: method.to_string(),
        target: target.to_string(),
        keep_alive: version == "HTTP/1.1",
        headers,
    };
    if head
        .header("Connection")
        .is_some_and(|value| value.eq_ignore_ascii_case("close"))
    {
        head.keep_alive = false;
    }
    Ok(Some(head))
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        206 => "Partial Content",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        416 => "Range Not Satisfiable",
        _ => "Error",
    }
}

fn write_reply(stream: &mut TcpStream, reply: Reply, keep_alive: bool) -> io::Result<()> {
    let mut head = format!("HTTP/1.1 {} {}\r\n", reply.status, reason(reply.status));
    let mut has_length = false;
    for (name, value) in &reply.headers {
        has_length |= name.eq_ignore_ascii_case("Content-Length");
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if !has_length {
        head.push_str("Content-Length: 0\r\n");
    }
    head.push_str(if keep_alive {
        "Connection: keep-alive\r\n\r\n"
    } else {
        "Connection: close\r\n\r\n"
    });
    stream.write_all(head.as_bytes())?;
    let Some(mut part) = reply.body else {
        return stream.flush();
    };
    part.file.seek(SeekFrom::Start(part.first))?;
    let sent = copy_part(&mut part.file.take(part.length), stream)?;
    // A file cut short since its length was read: the length sent is wrong, so close.
    if sent != part.length {
        return Err(bad("the file changed while it was sent"));
    }
    stream.flush()
}

fn copy_part(source: &mut impl Read, stream: &mut impl Write) -> io::Result<u64> {
    let mut buffer = vec![0; COPY_CHUNK];
    let mut sent = 0;
    loop {
        let read = match source.read(&mut buffer) {
            Ok(0) => return Ok(sent),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        stream.write_all(&buffer[..read])?;
        sent += read as u64;
    }
}

/// False when the connection closed before another request. `fill_buf`, unlike `read_line`,
/// hands a signal's interruption back instead of reading again.
fn request_waiting(reader: &mut impl BufRead) -> io::Result<bool> {
    loop {
        match reader.fill_buf() {
            Ok(bytes) => return Ok(!bytes.is_empty()),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

trait Waits {
    fn read_within(&mut self, buf: &mut [u8], wait: Duration) -> io::Result<usize>;
}

impl Waits for TcpStream {
    fn read_within(&mut self, buf: &mut [u8], wait: Duration) -> io::Result<usize> {
        let deadline = Instant::now() + wait;
        let mut polls = 0;
        nonblocking(self, |stream| loop {
            match stream.read(buf) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    let poll = if polls < FIRST_POLLS {
                        FIRST_POLL
                    } else {
                        POLL
                    };
                    polls += 1;
                    thread::sleep(poll.min(left));
                }
                result => return result,
            }
        })
    }
}

/// Reads only until `deadline`: a head sent a byte at a time, or a wait cut short by signals
/// and begun again, would otherwise hold its connection for as long as it likes.
struct Timed<S> {
    stream: S,
    deadline: Instant,
}

impl<S: Waits> Read for Timed<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let wait = self
            .deadline
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
            .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))?;
        self.stream.read_within(buf, wait)
    }
}

/// Waits at most `idle` in all for the next request.
fn next_request<S: Waits>(reader: &mut BufReader<Timed<S>>, idle: Duration) -> io::Result<bool> {
    reader.get_mut().deadline = Instant::now() + idle;
    request_waiting(reader)
}

fn serve_connection(
    table: &VideoTable,
    host: &str,
    stream: TcpStream,
    idle: Duration,
) -> io::Result<()> {
    stream.set_write_timeout(Some(idle))?;
    stream.set_nodelay(true)?;
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(Timed {
        stream,
        deadline: Instant::now(),
    });
    loop {
        if !next_request(&mut reader, idle)? {
            return Ok(());
        }
        reader.get_mut().deadline = Instant::now() + idle;
        let head = match read_head(&mut reader) {
            Ok(Some(head)) => head,
            Ok(None) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                return write_reply(&mut writer, Reply::empty(400), false);
            }
            Err(error) => return Err(error),
        };
        // Another name for this computer is how DNS rebinding reaches it; refused as unknown.
        if head.count("Host") != 1 || head.header("Host") != Some(host) {
            return write_reply(&mut writer, Reply::empty(404), false);
        }
        let has_body = head.header("Transfer-Encoding").is_some()
            || head
                .header("Content-Length")
                .is_some_and(|length| length.trim() != "0");
        if has_body {
            return write_reply(&mut writer, Reply::empty(400), false);
        }
        let reading = head.method == "GET" || head.method == "HEAD";
        let reply = if !reading {
            let mut reply = Reply::empty(405);
            reply.headers.push(("Allow", "GET, HEAD".to_string()));
            reply
        } else if !head.target.starts_with('/') {
            Reply::empty(404)
        } else {
            let path = head.target.split('?').next().unwrap_or_default();
            table.reply(head.method == "HEAD", path, head.header("Range"))
        };
        write_reply(&mut writer, reply, head.keep_alive)?;
        if !head.keep_alive {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{bytes, Show};
    use super::*;

    /// Its bytes, after `interrupts` reads cut short by a signal.
    struct Interrupted {
        bytes: io::Cursor<Vec<u8>>,
        interrupts: usize,
    }

    impl Read for Interrupted {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.interrupts > 0 {
                self.interrupts -= 1;
                return Err(io::ErrorKind::Interrupted.into());
            }
            self.bytes.read(buf)
        }
    }

    fn interrupted(bytes: &[u8]) -> Interrupted {
        Interrupted {
            bytes: io::Cursor::new(bytes.to_vec()),
            interrupts: 2,
        }
    }

    #[test]
    fn a_signal_while_waiting_for_a_request_is_not_a_close() {
        let mut waiting = BufReader::new(interrupted(b"GET / HTTP/1.1\r\n"));
        assert!(request_waiting(&mut waiting).unwrap());
        let mut closed = BufReader::new(interrupted(b""));
        assert!(!request_waiting(&mut closed).unwrap());
    }

    #[test]
    fn a_signal_while_a_file_is_read_does_not_cut_it_short() {
        let mut sent = Vec::new();
        let body = vec![7u8; COPY_CHUNK * 2 + 5];
        let copied = copy_part(&mut interrupted(&body), &mut sent).unwrap();
        assert_eq!(copied, body.len() as u64);
        assert_eq!(sent, body);
    }

    /// A socket no request comes on, whose every wait a signal cuts short.
    #[derive(Default)]
    struct Signalled {
        waits: Vec<Duration>,
    }

    impl Waits for Signalled {
        fn read_within(&mut self, _: &mut [u8], wait: Duration) -> io::Result<usize> {
            self.waits.push(wait);
            thread::sleep(Duration::from_millis(5));
            Err(io::ErrorKind::Interrupted.into())
        }
    }

    #[test]
    fn signals_while_waiting_for_a_request_do_not_stretch_the_wait() {
        let idle = Duration::from_millis(300);
        let (done, ended) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(Timed {
                stream: Signalled::default(),
                deadline: Instant::now(),
            });
            let result = next_request(&mut reader, idle).map_err(|error| error.kind());
            let _ = done.send((result, reader.into_inner().stream.waits));
        });
        let (result, waits) = ended
            .recv_timeout(Duration::from_secs(10))
            .expect("the wait for a request never ended");
        assert_eq!(result, Err(io::ErrorKind::TimedOut));
        assert!(waits.len() > 1, "{waits:?}");
        assert!(waits.windows(2).all(|pair| pair[1] < pair[0]), "{waits:?}");
    }

    struct Server {
        show: Show,
        origin: String,
    }

    impl Server {
        fn start(limits: Limits) -> Self {
            let show = Show::new();
            let origin = start(show.table.clone(), limits).unwrap();
            Self { show, origin }
        }

        fn host(&self) -> &str {
            self.origin.trim_start_matches("http://")
        }

        fn connect(&self) -> TcpStream {
            let stream = TcpStream::connect(self.host()).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            stream
        }

        /// The served URL's path, with its token.
        fn serve(&self, name: &str, content: &[u8]) -> String {
            let path = self.show.file(name, content);
            let url = self.show.table.serve("t", "aux1", &path).unwrap();
            url.trim_start_matches(&self.origin).to_string()
        }
    }

    struct Answer {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    impl Answer {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(own, _)| own.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
        }
    }

    /// Reads one response; None when the server closed without one.
    fn answer(reader: &mut impl BufRead, head_only: bool) -> Option<Answer> {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let status = line.split(' ').nth(1)?.parse().ok()?;
        let mut headers = Vec::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).ok()?;
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            let (name, value) = line.split_once(':')?;
            headers.push((name.trim().to_string(), value.trim().to_string()));
        }
        let mut answer = Answer {
            status,
            headers,
            body: Vec::new(),
        };
        let length: u64 = answer.header("Content-Length")?.parse().ok()?;
        if !head_only {
            reader.take(length).read_to_end(&mut answer.body).ok()?;
        }
        Some(answer)
    }

    fn ask(server: &Server, request: &str) -> Option<Answer> {
        let mut stream = server.connect();
        stream.write_all(request.as_bytes()).unwrap();
        answer(&mut BufReader::new(stream), request.starts_with("HEAD"))
    }

    fn get(server: &Server, path: &str, extra: &str) -> Option<Answer> {
        let host = server.host().to_string();
        ask(
            server,
            &format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{extra}\r\n"),
        )
    }

    #[test]
    fn a_wrong_token_gets_an_empty_404() {
        let server = Server::start(Limits::default());
        let path = server.serve("a.mp4", b"video");
        assert_eq!(get(&server, &path, "").unwrap().body, b"video");
        let (_, rest) = path[1..].split_once('/').unwrap();
        for wrong in [
            format!("/{rest}"),
            format!("/nottoken/{rest}"),
            "/".to_string(),
        ] {
            let answer = get(&server, &wrong, "").unwrap();
            assert_eq!(answer.status, 404, "{wrong}");
            assert!(answer.body.is_empty(), "{wrong}");
        }
        assert!(server.origin.starts_with("http://127.0.0.1:"));
        // The token is 128 bits of hex, fresh for each server.
        let token = path[1..].split('/').next().unwrap();
        assert_eq!(token.len(), 32);
        assert!(token.bytes().all(|byte| byte.is_ascii_hexdigit()));
        let other = Server::start(Limits::default());
        assert_ne!(other.serve("a.mp4", b"video"), path);
    }

    #[test]
    fn a_token_is_16_bytes_from_the_system() {
        let tokens: std::collections::HashSet<String> =
            (0..1000).map(|_| new_token().unwrap()).collect();
        assert_eq!(tokens.len(), 1000);
        for token in &tokens {
            assert_eq!(token.len(), 32);
            assert!(token
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')));
        }
    }

    #[test]
    fn a_wrong_host_gets_an_empty_404() {
        let server = Server::start(Limits::default());
        let path = server.serve("a.mp4", b"video");
        let port = server.host().rsplit(':').next().unwrap().to_string();
        for host in [
            format!("Host: localhost:{port}\r\n"),
            format!("Host: evil.example:{port}\r\n"),
            "Host: 127.0.0.1\r\n".to_string(),
            String::new(),
            format!("Host: 127.0.0.1:{port}\r\nHost: evil.example\r\n"),
        ] {
            let answer = ask(&server, &format!("GET {path} HTTP/1.1\r\n{host}\r\n")).unwrap();
            assert_eq!(answer.status, 404, "{host:?}");
            assert!(answer.body.is_empty(), "{host:?}");
        }
    }

    #[test]
    fn without_a_range_the_whole_file_is_streamed() {
        let server = Server::start(Limits::default());
        let content = bytes(9 * 1024 * 1024 + 7);
        let path = server.serve("big.mp4", &content);
        let answer = get(&server, &path, "").unwrap();
        assert_eq!(answer.status, 200);
        assert_eq!(answer.header("Content-Length"), Some("9437191"));
        assert_eq!(answer.body, content);
        let part = get(&server, &path, "Range: bytes=5000000-\r\n").unwrap();
        assert_eq!(part.status, 206);
        assert_eq!(part.body, &content[5_000_000..]);
        assert_eq!(
            part.header("Content-Range"),
            Some("bytes 5000000-9437190/9437191")
        );
    }

    #[test]
    fn one_connection_carries_several_requests() {
        let server = Server::start(Limits::default());
        let path = server.serve("a.webm", &bytes(1000));
        let host = server.host().to_string();
        let mut stream = server.connect();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        for range in ["0-9", "10-19", "990-"] {
            let request =
                format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nRange: bytes={range}\r\n\r\n");
            stream.write_all(request.as_bytes()).unwrap();
            let answer = answer(&mut reader, false).unwrap();
            assert_eq!(answer.status, 206, "{range}");
            assert_eq!(answer.header("Connection"), Some("keep-alive"));
        }
        let head = format!("HEAD {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        stream.write_all(head.as_bytes()).unwrap();
        let answer = answer(&mut reader, true).unwrap();
        assert_eq!(answer.status, 200);
        assert_eq!(answer.header("Content-Length"), Some("1000"));
        let mut rest = Vec::new();
        reader.read_to_end(&mut rest).unwrap();
        assert!(
            rest.is_empty(),
            "a HEAD answer has no body, then the connection closes"
        );
    }

    #[test]
    fn a_kept_connection_is_answered_after_a_rest_and_when_it_reads_slowly() {
        let server = Server::start(Limits::default());
        let content = bytes(32 * 1024 * 1024);
        let path = server.serve("big.mp4", &content);
        let host = server.host().to_string();
        let mut stream = server.connect();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        for _ in 0..2 {
            // Long enough for the server to be waiting, then for its reply to fill the socket.
            thread::sleep(Duration::from_millis(200));
            let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n");
            stream.write_all(request.as_bytes()).unwrap();
            thread::sleep(Duration::from_millis(200));
            let answer = answer(&mut reader, false).unwrap();
            assert_eq!(answer.body.len(), content.len());
            assert!(answer.body == content);
        }
    }

    #[test]
    fn only_reading_requests_without_a_body_are_answered() {
        let server = Server::start(Limits::default());
        let path = server.serve("a.mp4", b"video");
        let host = server.host().to_string();
        let post = ask(
            &server,
            &format!("POST {path} HTTP/1.1\r\nHost: {host}\r\n\r\n"),
        )
        .unwrap();
        assert_eq!(post.status, 405);
        assert_eq!(post.header("Allow"), Some("GET, HEAD"));
        let with_body =
            format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nContent-Length: 4\r\n\r\nbody");
        assert_eq!(ask(&server, &with_body).unwrap().status, 400);
        for bad in [
            format!("GET {path} HTTP/2\r\nHost: {host}\r\n\r\n"),
            format!("GET {path}\r\nHost: {host}\r\n\r\n"),
            format!(
                "GET {path} HTTP/1.1\r\nHost: {host}\r\nX-Long: {}\r\n\r\n",
                "a".repeat(9000)
            ),
        ] {
            assert_eq!(ask(&server, &bad).unwrap().status, 400);
        }
        let absolute = format!("GET http://{host}{path} HTTP/1.1\r\nHost: {host}\r\n\r\n");
        assert_eq!(ask(&server, &absolute).unwrap().status, 404);
    }

    #[test]
    fn a_silent_connection_is_closed_and_holds_no_one_up() {
        let server = Server::start(Limits {
            connections: 2,
            idle: Duration::from_millis(300),
        });
        let path = server.serve("a.mp4", b"video");
        let silent = server.connect();
        // Another connection is answered while the first says nothing.
        assert_eq!(get(&server, &path, "").unwrap().body, b"video");
        let started = Instant::now();
        let mut rest = Vec::new();
        let _ = (&silent).read_to_end(&mut rest);
        assert!(rest.is_empty());
        let waited = started.elapsed();
        assert!(waited < Duration::from_secs(5), "closed after {waited:?}");
    }

    #[test]
    fn a_head_sent_a_byte_at_a_time_has_one_deadline() {
        let server = Server::start(Limits {
            connections: 2,
            idle: Duration::from_millis(300),
        });
        let mut slow = server.connect();
        slow.set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let host = server.host().to_string();
        slow.write_all(format!("GET / HTTP/1.1\r\nHost: {host}\r\nX-Slow: ").as_bytes())
            .unwrap();
        let started = Instant::now();
        // Each byte well within the wait between reads, the head never done.
        let closed = loop {
            if started.elapsed() > Duration::from_secs(3) {
                break false;
            }
            if slow.write_all(b"a").is_err() {
                break true;
            }
            match slow.read(&mut [0u8; 64]) {
                Ok(_) => break true,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) if error.kind() == io::ErrorKind::TimedOut => {}
                Err(_) => break true,
            }
            thread::sleep(Duration::from_millis(50));
        };
        assert!(closed, "still open after {:?}", started.elapsed());
        assert!(started.elapsed() < Duration::from_millis(1_500));
    }

    #[test]
    fn each_request_of_a_kept_connection_has_its_own_deadline() {
        let server = Server::start(Limits {
            connections: 2,
            idle: Duration::from_millis(800),
        });
        let path = server.serve("a.mp4", b"video");
        let host = server.host().to_string();
        let stream = server.connect();
        let mut writer = stream.try_clone().unwrap();
        let mut reader = BufReader::new(stream);
        // Each head comes in two parts, so its deadline is waited on; the gaps stay far inside
        // it, as a loaded runner can stretch a short sleep tenfold. Two deadlines go by in all.
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(1_700) {
            writer
                .write_all(format!("GET {path} HTTP/1.1\r\n").as_bytes())
                .unwrap();
            thread::sleep(Duration::from_millis(30));
            writer
                .write_all(format!("Host: {host}\r\n\r\n").as_bytes())
                .unwrap();
            let asked = started.elapsed();
            let body = answer(&mut reader, false).map(|answer| answer.body);
            assert_eq!(body.as_deref(), Some(&b"video"[..]), "asked at {asked:?}");
        }
    }

    #[test]
    fn a_connection_past_the_limit_is_closed_unanswered() {
        let server = Server::start(Limits {
            connections: 2,
            idle: Duration::from_millis(500),
        });
        let path = server.serve("a.mp4", b"video");
        let held = [server.connect(), server.connect()];
        // Let the server take both before the third arrives.
        thread::sleep(Duration::from_millis(100));
        assert!(get(&server, &path, "").is_none());
        drop(held);
        // Once the held ones are closed, there is room again.
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(answer) = get(&server, &path, "") {
                assert_eq!(answer.body, b"video");
                break;
            }
            assert!(
                Instant::now() < deadline,
                "no room after the held ones closed"
            );
            thread::sleep(Duration::from_millis(50));
        }
    }
}
