use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use reqwest::Url;

/// Returns true if `url` is `https` with a public host and no userinfo.
///
/// Rejects `localhost` names and IP literals that are loopback, private,
/// link-local, shared (CGNAT), unspecified, broadcast or documentation
/// addresses, including IPv4-mapped IPv6 forms. This is the rule for URLs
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

fn is_localhost_name(name: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    name == "localhost" || name.ends_with(".localhost")
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_ipv4(ip),
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(mapped) => is_public_ipv4(mapped),
            None => is_public_ipv6(ip),
        },
    }
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let [first, second, ..] = ip.octets();
    let shared_cgnat = first == 100 && (64..128).contains(&second);
    !(ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_documentation()
        || shared_cgnat
        || first == 0)
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    !(ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_unique_local()
        || ip.is_unicast_link_local()
        || ip.is_multicast())
}
