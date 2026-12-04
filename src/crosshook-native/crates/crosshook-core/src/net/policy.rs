use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use reqwest::Url;

/// Returns true if `url` is `https` with a public host and no userinfo.
///
/// Rejects single-label names, `localhost` and LAN-only suffixes
/// ([`LAN_SUFFIXES`]), and IP literals that are loopback, private,
/// link-local, shared (CGNAT), unspecified, broadcast, multicast, reserved,
/// benchmarking, documentation, Teredo or discard addresses, including IPv6
/// forms that embed an IPv4 address (mapped, compatible, translated, NAT64
/// and 6to4). This is the rule for URLs
/// that come from user-editable settings, such as discovery sources. It
/// checks the URL only: a public name that resolves to a private address is
/// not caught here.
pub(crate) fn is_public_https_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(is_public_host)
}

/// `host` is `Url::host_str` output: lowercased, IPv4 in dotted form and
/// IPv6 in brackets.
fn is_public_host(host: &str) -> bool {
    let literal = host
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(host);
    match literal.parse::<IpAddr>() {
        Ok(ip) => is_public_ip(ip),
        Err(_) => !host.is_empty() && !is_localhost_name(host),
    }
}

/// Name suffixes that only resolve on a local network.
const LAN_SUFFIXES: &[&str] = &["localhost", "local", "internal", "lan", "home.arpa"];

fn is_localhost_name(name: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    !name.contains('.')
        || LAN_SUFFIXES.iter().any(|suffix| {
            name == *suffix
                || name
                    .strip_suffix(suffix)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        })
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_ipv4(ip),
        IpAddr::V6(ip) => match embedded_ipv4(ip) {
            Some(embedded) => is_public_ipv4(embedded),
            None => is_public_ipv6(ip),
        },
    }
}

/// The IPv4 address an IPv6 literal carries: IPv4-mapped (`::ffff:a.b.c.d`),
/// IPv4-compatible (`::a.b.c.d`), IPv4-translated (`::ffff:0:a.b.c.d`),
/// NAT64 (`64:ff9b::/96` and local-use `64:ff9b:1::/48`) or 6to4
/// (`2002::/16`). `::` and `::1` are left to the IPv6 rule.
fn embedded_ipv4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let segments = ip.segments();
    let octets = ip.octets();
    let low = Ipv4Addr::new(octets[12], octets[13], octets[14], octets[15]);
    if let Some(mapped) = ip.to_ipv4_mapped() {
        Some(mapped)
    } else if (segments[..6] == [0; 6] && !ip.is_loopback() && !ip.is_unspecified())
        || segments[..6] == [0, 0, 0, 0, 0xffff, 0]
        || segments[..6] == [0x64, 0xff9b, 0, 0, 0, 0]
        || segments[..3] == [0x64, 0xff9b, 1]
    {
        Some(low)
    } else if segments[0] == 0x2002 {
        Some(Ipv4Addr::new(octets[2], octets[3], octets[4], octets[5]))
    } else {
        None
    }
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let [first, second, third, _] = ip.octets();
    let shared_cgnat = first == 100 && (64..128).contains(&second);
    let ietf_protocol = first == 192 && second == 0 && third == 0;
    let benchmarking = first == 198 && (second == 18 || second == 19);
    let reserved = first >= 240;
    !(ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || shared_cgnat
        || ietf_protocol
        || benchmarking
        || reserved
        || first == 0)
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    let segments = ip.segments();
    let site_local = (segments[0] & 0xffc0) == 0xfec0;
    let documentation = segments[0] == 0x2001 && segments[1] == 0x0db8;
    let teredo = segments[0] == 0x2001 && segments[1] == 0;
    let discard = segments[..4] == [0x100, 0, 0, 0];
    !(ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_unique_local()
        || ip.is_unicast_link_local()
        || ip.is_multicast()
        || site_local
        || documentation
        || teredo
        || discard)
}
