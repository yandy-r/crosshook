use std::fmt;

use serde::{Deserialize, Serialize};

/// Supported image types for a game entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameImageType {
    Cover,
    Hero,
    Capsule,
    Portrait,
    Background,
}

impl fmt::Display for GameImageType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cover => write!(f, "cover"),
            Self::Hero => write!(f, "hero"),
            Self::Capsule => write!(f, "capsule"),
            Self::Portrait => write!(f, "portrait"),
            Self::Background => write!(f, "background"),
        }
    }
}

/// The upstream source that supplied an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameImageSource {
    SteamCdn,
    SteamGridDb,
}

impl fmt::Display for GameImageSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SteamCdn => write!(f, "steam_cdn"),
            Self::SteamGridDb => write!(f, "steamgriddb"),
        }
    }
}

/// Errors that can occur during image download and cache operations.
#[derive(Debug)]
pub enum GameImageError {
    /// The `app_id` contains characters other than ASCII digits.
    InvalidAppId,
    /// The filename component contains path separators.
    InvalidFilename,
    /// The resolved path escaped the expected cache base directory.
    PathEscaped,
    /// `canonicalize` or a path operation produced no valid parent.
    InvalidPath,
    /// The downloaded content exceeds the 5 MB size limit.
    TooLarge,
    /// The magic bytes indicate a format outside the allow-list.
    ForbiddenFormat(String),
    /// An I/O error occurred (directory creation, file write, etc.).
    Io(std::io::Error),
    /// An HTTP / network error occurred.
    ///
    /// Build it only through [`GameImageError::network`] (or `From`), which
    /// strips the request URL so it never reaches error text or logs.
    Network(reqwest::Error),
    /// The HTTP client could not be constructed.
    ClientBuild(reqwest::Error),
    /// The metadata store operation failed.
    Store(String),
    /// The upstream API returned HTTP 401 or 403 (bad or expired API key).
    AuthFailure { status: u16, message: String },
    /// An image URL (from an upstream API response or a redirect) failed the
    /// client's URL policy. Deliberately carries no URL so it cannot leak into
    /// logs or the UI.
    DisallowedUrl,
}

impl fmt::Display for GameImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAppId => write!(f, "app_id must be a non-empty decimal integer"),
            Self::InvalidFilename => write!(
                f,
                "filename must be a plain basename with no path separators"
            ),
            Self::PathEscaped => write!(
                f,
                "constructed cache path escaped the expected base directory"
            ),
            Self::InvalidPath => {
                write!(f, "could not compute parent of the constructed cache path")
            }
            Self::TooLarge => write!(f, "image response exceeds the 5 MB size limit"),
            Self::ForbiddenFormat(mime) => write!(
                f,
                "image format '{mime}' is not permitted (allowed: jpeg, png, webp)"
            ),
            Self::Io(error) => write!(f, "I/O error: {error}"),
            Self::Network(error) => write!(f, "network error: {error}"),
            Self::ClientBuild(error) => write!(f, "failed to build HTTP client: {error}"),
            Self::Store(msg) => write!(f, "metadata store error: {msg}"),
            Self::AuthFailure { status, message } => {
                write!(f, "API authentication failed (HTTP {status}): {message}")
            }
            Self::DisallowedUrl => write!(f, "image URL is not an allowed https host"),
        }
    }
}

impl std::error::Error for GameImageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Network(error) => Some(error),
            Self::ClientBuild(error) => Some(error),
            _ => None,
        }
    }
}

impl From<std::io::Error> for GameImageError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl GameImageError {
    /// Wraps a transport error with its request URL stripped, so neither the
    /// error text nor its logs carry the URL.
    pub fn network(error: reqwest::Error) -> Self {
        Self::Network(error.without_url())
    }
}

impl From<reqwest::Error> for GameImageError {
    fn from(error: reqwest::Error) -> Self {
        Self::network(error)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_background_produces_background_string() {
        assert_eq!(GameImageType::Background.to_string(), "background");
    }

    #[test]
    fn display_all_variants_match_snake_case() {
        assert_eq!(GameImageType::Cover.to_string(), "cover");
        assert_eq!(GameImageType::Hero.to_string(), "hero");
        assert_eq!(GameImageType::Capsule.to_string(), "capsule");
        assert_eq!(GameImageType::Portrait.to_string(), "portrait");
        assert_eq!(GameImageType::Background.to_string(), "background");
    }

    #[test]
    fn auth_failure_display_includes_status_and_message() {
        let err = GameImageError::AuthFailure {
            status: 401,
            message: "invalid key".to_string(),
        };
        let display = err.to_string();
        assert!(display.contains("401"));
        assert!(display.contains("invalid key"));
    }

    #[test]
    fn auth_failure_display_403() {
        let err = GameImageError::AuthFailure {
            status: 403,
            message: "forbidden".to_string(),
        };
        let display = err.to_string();
        assert_eq!(display, "API authentication failed (HTTP 403): forbidden");
    }
}
