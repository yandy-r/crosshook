use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use reqwest::redirect::Policy;
use reqwest::Url;

/// Maximum redirect hops followed for one request.
const MAX_REDIRECTS: usize = 5;

/// Decides whether a URL may be requested, for the first request and for
/// every redirect target.
pub(crate) type UrlRule = Arc<dyn Fn(&Url) -> bool + Send + Sync>;

/// A failed checked fetch. No variant carries a URL.
#[derive(Debug)]
pub(crate) enum FetchError {
    /// The URL failed to parse, failed the rule, or redirected to a URL that
    /// failed it (or past the hop cap).
    DisallowedUrl,
    /// The response body exceeded the caller's byte cap.
    TooLarge,
    /// A transport or HTTP status error, with its URL stripped.
    Network(reqwest::Error),
}

impl FetchError {
    /// Wraps a reqwest error with its request URL removed.
    pub(crate) fn network(error: reqwest::Error) -> Self {
        Self::Network(error.without_url())
    }
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DisallowedUrl => write!(f, "request URL is not allowed"),
            Self::TooLarge => write!(f, "response body exceeds the size limit"),
            Self::Network(error) => write!(f, "network error: {error}"),
        }
    }
}

impl std::error::Error for FetchError {}

/// Builds a client that follows at most [`MAX_REDIRECTS`] redirects, and only
/// to URLs that pass `rule`. A stopped redirect surfaces as a 3xx response,
/// which [`send_checked`] reports as [`FetchError::DisallowedUrl`].
pub(crate) fn build_client(timeout: Duration, rule: UrlRule) -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(timeout)
        .user_agent(format!("CrossHook/{}", env!("CARGO_PKG_VERSION")))
        // A redirect must not hand the previous URL (search terms included)
        // to the next host.
        .referer(false)
        .redirect(Policy::custom(move |attempt| {
            // `previous()` holds every URL already requested, the first one
            // included, so it reaches `MAX_REDIRECTS` on the last allowed hop.
            if attempt.previous().len() <= MAX_REDIRECTS && rule(attempt.url()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
}

/// Sends a GET for `url` after checking it against `rule`, at the network
/// boundary, so a URL persisted before the rule existed is still checked.
///
/// A redirect the client did not follow is reported as
/// [`FetchError::DisallowedUrl`] instead of being read as the response.
/// HTTP status errors are left to the caller, which may treat some (such as
/// 404) as data.
pub(crate) async fn send_checked(
    client: &reqwest::Client,
    url: &str,
    rule: &(dyn Fn(&Url) -> bool + Send + Sync),
) -> Result<reqwest::Response, FetchError> {
    let url = Url::parse(url).map_err(|_| FetchError::DisallowedUrl)?;
    if !rule(&url) {
        return Err(FetchError::DisallowedUrl);
    }
    let response = client.get(url).send().await.map_err(FetchError::network)?;
    if response.status().is_redirection() {
        return Err(FetchError::DisallowedUrl);
    }
    Ok(response)
}
