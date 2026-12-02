//! The allow-list for links CrossHook opens in the user's browser.
//!
//! Every external link goes through [`validate`] before anything leaves the
//! process. Only `https` links to an allowed host pass: a host of
//! [`ALLOWED_HOSTS`] or a subdomain of one, or exactly a host of
//! [`EXACT_HOSTS`].
//! The caller opens the returned, re-serialized [`Url`], never the raw input,
//! so the browser sees exactly the URL that was checked.
//!
//! Classic keeps its Tauri capability list (`src-tauri/capabilities/default.json`)
//! as defense in depth; this module is the enforced rule for the native UI.

use std::fmt;

use url::Host;
pub use url::Url;

/// Hosts an external link may point to: the exact host or any subdomain.
///
/// ProtonDB and SteamGridDB serve the pages the UI links to.
pub const ALLOWED_HOSTS: &[&str] = &["protondb.com", "steamgriddb.com"];

/// Hosts an external link may point to only as written, with no subdomain.
///
/// `github.com`, `wiki.cachyos.org` and `wiki.winehq.org` are the documentation
/// hosts of the built-in host readiness catalog (the Open docs buttons of the
/// onboarding wizard). They are exact on purpose: the catalog's `docs_url` can
/// come from a user file, and a subdomain of `github.com` such as
/// `gist.github.com` or `api.github.com` serves user content or an API, not
/// documentation. Any path on the exact host is still opened (GitHub hosts
/// every repository's pages), which is the tradeoff of a host-level list.
pub const EXACT_HOSTS: &[&str] = &["github.com", "wiki.cachyos.org", "wiki.winehq.org"];

/// Longest accepted link, in bytes.
pub const MAX_LINK_LEN: usize = 2048;

/// Why a link was refused. Messages never echo the link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkError {
    /// The input is empty.
    Empty,
    /// The input is longer than [`MAX_LINK_LEN`].
    TooLong,
    /// The input holds whitespace or control characters, which URL parsing
    /// would silently strip.
    UnexpectedCharacters,
    /// The input holds non-ASCII characters. Links CrossHook builds are
    /// ASCII (percent-encoded); refusing the rest keeps IDN homographs and
    /// full-width lookalikes out without relying on IDNA mapping.
    NonAscii,
    /// The input is not an absolute URL.
    Malformed,
    /// The scheme is not `https`.
    SchemeNotAllowed,
    /// The URL carries a user name or password.
    CredentialsNotAllowed,
    /// The URL names a port other than the `https` default.
    PortNotAllowed,
    /// The host is an IP address, or not on [`ALLOWED_HOSTS`] or [`EXACT_HOSTS`].
    HostNotAllowed,
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "the link is empty",
            Self::TooLong => "the link is too long",
            Self::UnexpectedCharacters => "the link contains spaces or control characters",
            Self::NonAscii => "the link contains non-ASCII characters",
            Self::Malformed => "the link is not a valid web address",
            Self::SchemeNotAllowed => "only https links can be opened",
            Self::CredentialsNotAllowed => "links with a user name or password cannot be opened",
            Self::PortNotAllowed => "links with a custom port cannot be opened",
            Self::HostNotAllowed => "links to this site cannot be opened",
        })
    }
}

impl std::error::Error for LinkError {}

/// Checks `input` against the allow-list and returns the normalized URL to
/// open.
///
/// Rules, in order: non-empty, at most [`MAX_LINK_LEN`] bytes, no whitespace
/// or control characters, ASCII only, parses as an absolute URL, scheme `https`, no user
/// name or password, default port, and a domain host equal to an
/// [`EXACT_HOSTS`] or [`ALLOWED_HOSTS`] entry, or ending in `.` plus an
/// [`ALLOWED_HOSTS`] entry. A homograph
/// (`prоtondb.com` with a Cyrillic `о`) is refused as non-ASCII, and its
/// punycode form (`xn--…`) and a trailing-dot host do not match the list.
pub fn validate(input: &str) -> Result<Url, LinkError> {
    if input.is_empty() {
        return Err(LinkError::Empty);
    }
    if input.len() > MAX_LINK_LEN {
        return Err(LinkError::TooLong);
    }
    if input.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(LinkError::UnexpectedCharacters);
    }
    if !input.is_ascii() {
        return Err(LinkError::NonAscii);
    }
    let url = Url::parse(input).map_err(|_| LinkError::Malformed)?;
    if url.scheme() != "https" {
        return Err(LinkError::SchemeNotAllowed);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(LinkError::CredentialsNotAllowed);
    }
    // `Url` drops the scheme's default port, so any port left is a custom one.
    if url.port().is_some() {
        return Err(LinkError::PortNotAllowed);
    }
    match url.host() {
        Some(Host::Domain(host)) if is_allowed_host(host) => Ok(url),
        _ => Err(LinkError::HostNotAllowed),
    }
}

/// Whether `host` (ASCII, lowercased by `Url`) is an exact host, an allowed
/// host or a subdomain of an allowed host.
fn is_allowed_host(host: &str) -> bool {
    if host.split('.').any(str::is_empty) {
        return false;
    }
    EXACT_HOSTS.contains(&host)
        || ALLOWED_HOSTS.iter().any(|allowed| {
            host == *allowed
                || host
                    .strip_suffix(allowed)
                    .is_some_and(|prefix| prefix.len() > 1 && prefix.ends_with('.'))
        })
}

#[cfg(test)]
mod tests;
