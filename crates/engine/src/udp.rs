//! Reading a UDP socket with a limit on the wait.

use std::io::{self, ErrorKind};
use std::net::{SocketAddr, UdpSocket};
use std::time::Duration;

use mio::{Events, Interest, Poll, Token};

const SEND_TRIES: usize = 20;

/// Not `set_read_timeout`: on Windows a packet that comes just as that timeout ends can be lost.
pub struct UdpReader {
    socket: mio::net::UdpSocket,
    poll: Poll,
    events: Events,
}

impl UdpReader {
    pub fn new(socket: UdpSocket) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        let mut socket = mio::net::UdpSocket::from_std(socket);
        let poll = Poll::new()?;
        poll.registry()
            .register(&mut socket, Token(0), Interest::READABLE)?;
        Ok(Self {
            socket,
            poll,
            events: Events::with_capacity(1),
        })
    }

    /// `WouldBlock` when nothing came within `wait`, and sometimes sooner.
    pub fn recv_from(
        &mut self,
        buffer: &mut [u8],
        wait: Duration,
    ) -> io::Result<(usize, SocketAddr)> {
        // First: the poll tells of a packet once, and several may be waiting.
        match self.socket.recv_from(buffer) {
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            done => return done,
        }
        match self.poll.poll(&mut self.events, Some(wait)) {
            Err(error) if error.kind() != ErrorKind::Interrupted => Err(error),
            _ => self.socket.recv_from(buffer),
        }
    }

    /// A full send buffer is tried again for about 20 ms, and then the packet is given up.
    pub fn send_to(&self, bytes: &[u8], to: SocketAddr) -> io::Result<usize> {
        for _ in 0..SEND_TRIES {
            match self.socket.send_to(bytes, to) {
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                done => return done,
            }
        }
        self.socket.send_to(bytes, to)
    }
}
