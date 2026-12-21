//! Where Cuebo's own sockets send from, so an input can drop what Cuebo sent itself.

use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Kept apart by protocol: Art-Net in drops only Cuebo's Art-Net, OSC in only its OSC.
pub(crate) struct OwnSockets(Mutex<Vec<SocketAddr>>);

pub(crate) static ARTNET: OwnSockets = OwnSockets::new();
pub(crate) static OSC: OwnSockets = OwnSockets::new();

impl OwnSockets {
    const fn new() -> Self {
        OwnSockets(Mutex::new(Vec::new()))
    }

    fn list(&self) -> MutexGuard<'_, Vec<SocketAddr>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps the socket's address among these while the returned guard lives.
    pub(crate) fn register(&'static self, socket: &UdpSocket) -> OwnSocket {
        let address = socket.local_addr().ok();
        if let Some(address) = address {
            self.list().push(address);
        }
        OwnSocket {
            sockets: self,
            address,
        }
    }

    pub(crate) fn addresses(&self) -> Vec<SocketAddr> {
        self.list().clone()
    }

    /// Whether `from` is one of these, read under the lock.
    pub(crate) fn sent(&self, from: SocketAddr, mut local: impl FnMut(IpAddr) -> bool) -> bool {
        self.list()
            .iter()
            .any(|own| from_own_socket(*own, from, &mut local))
    }
}

pub(crate) struct OwnSocket {
    sockets: &'static OwnSockets,
    address: Option<SocketAddr>,
}

impl Drop for OwnSocket {
    fn drop(&mut self) {
        let Some(address) = self.address else {
            return;
        };
        let mut list = self.sockets.list();
        if let Some(place) = list.iter().position(|own| *own == address) {
            list.swap_remove(place);
        }
    }
}

/// A socket bound to every interface is heard from loopback or from any address of this machine,
/// which `local` tells.
pub fn from_own_socket(
    own: SocketAddr,
    from: SocketAddr,
    local: impl FnOnce(IpAddr) -> bool,
) -> bool {
    from == own
        || (own.port() == from.port()
            && own.ip().is_unspecified()
            && (from.ip().is_loopback() || local(from.ip())))
}
