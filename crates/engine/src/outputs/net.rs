//! The machine's IPv4 network interfaces, for choosing where Art-Net goes.

use std::net::Ipv4Addr;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterfaceInfo {
    pub name: String,
    pub address: Ipv4Addr,
    pub broadcast: Ipv4Addr,
}

/// IPv4 interfaces, without loopback.
pub fn interfaces() -> Vec<InterfaceInfo> {
    let Ok(found) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    found
        .into_iter()
        .filter(|interface| !interface.is_loopback())
        .filter_map(|interface| match interface.addr {
            if_addrs::IfAddr::V4(v4) => Some(InterfaceInfo {
                name: interface.name,
                address: v4.ip,
                broadcast: v4
                    .broadcast
                    .unwrap_or_else(|| broadcast_of(v4.ip, v4.netmask)),
            }),
            if_addrs::IfAddr::V6(_) => None,
        })
        .collect()
}

fn broadcast_of(address: Ipv4Addr, netmask: Ipv4Addr) -> Ipv4Addr {
    Ipv4Addr::from(u32::from(address) | !u32::from(netmask))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_broadcast_address_is_the_subnet_with_every_host_bit_set() {
        let address = Ipv4Addr::new(192, 168, 1, 10);
        assert_eq!(
            broadcast_of(address, Ipv4Addr::new(255, 255, 255, 0)),
            Ipv4Addr::new(192, 168, 1, 255)
        );
        assert_eq!(
            broadcast_of(Ipv4Addr::new(10, 1, 2, 3), Ipv4Addr::new(255, 0, 0, 0)),
            Ipv4Addr::new(10, 255, 255, 255)
        );
    }

    #[test]
    fn interfaces_leave_out_loopback() {
        assert!(interfaces()
            .iter()
            .all(|found| !found.address.is_loopback()));
    }
}
