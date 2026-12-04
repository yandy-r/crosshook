//! Shared outbound HTTP policy for fetches of external data.
//!
//! One rule per caller decides which URLs may be requested
//! ([`UrlRule`]). [`build_client`] applies it to every redirect target,
//! [`send_checked`] applies it to the request URL at the network boundary,
//! and [`read_body_limited`] reads a response body through a streamed byte
//! cap. Errors carry no URL, so they cannot leak into logs or the UI.

mod body;
mod policy;
mod request;
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;

pub(crate) use body::read_body_limited;
pub(crate) use policy::is_public_https_url;
#[cfg(test)]
pub(crate) use request::UrlRule;
pub(crate) use request::{build_client, send_checked, FetchError};
