use std::io;
use std::net::TcpStream;

/// Runs `read` on the stream made nonblocking, and makes it blocking again for the writes.
/// Not a read timeout: on Windows data that comes just as that timeout ends can be lost.
pub fn nonblocking<T>(
    stream: &mut TcpStream,
    read: impl FnOnce(&mut TcpStream) -> io::Result<T>,
) -> io::Result<T> {
    stream.set_nonblocking(true)?;
    let result = read(stream);
    stream.set_nonblocking(false)?;
    result
}
