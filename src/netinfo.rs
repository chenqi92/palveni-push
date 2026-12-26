use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Returns `true` when `ip` belongs to this machine or a private/home network.
/// Mirrors `palveni-connect`'s LAN perimeter so the admin console is never
/// accidentally exposed to the public internet when running in Docker or on a NAS.
pub fn is_local_network(ip: IpAddr, allow_cgnat: bool) -> bool {
    match ip {
        IpAddr::V4(v4) => is_local_v4(v4, allow_cgnat),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                is_local_v4(mapped, allow_cgnat)
            } else {
                is_local_v6(v6)
            }
        }
    }
}

fn is_local_v4(ip: Ipv4Addr, allow_cgnat: bool) -> bool {
    let octets = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || (allow_cgnat && octets[0] == 100 && (64..=127).contains(&octets[1]))
}

fn is_local_v6(ip: Ipv6Addr) -> bool {
    let seg0 = ip.segments()[0];
    ip.is_loopback()
        || (seg0 & 0xfe00) == 0xfc00 // Unique Local Address (fc00::/7)
        || (seg0 & 0xffc0) == 0xfe80 // Link-Local (fe80::/10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_lan_and_rejects_public_ips() {
        assert!(is_local_network("127.0.0.1".parse().unwrap(), false));
        assert!(is_local_network("192.168.50.10".parse().unwrap(), false));
        assert!(is_local_network("10.0.0.5".parse().unwrap(), false));
        assert!(is_local_network("172.18.0.2".parse().unwrap(), false));
        assert!(is_local_network("100.88.1.4".parse().unwrap(), true));
        assert!(!is_local_network("100.88.1.4".parse().unwrap(), false));
        assert!(is_local_network("::1".parse().unwrap(), false));
        assert!(is_local_network("fd12:3456::1".parse().unwrap(), false));
        assert!(is_local_network(
            "::ffff:192.168.1.8".parse().unwrap(),
            false
        ));
        assert!(!is_local_network("8.8.8.8".parse().unwrap(), true));
        assert!(!is_local_network("1.1.1.1".parse().unwrap(), true));
        assert!(!is_local_network(
            "2606:4700:4700::1111".parse().unwrap(),
            true
        ));
    }
}
