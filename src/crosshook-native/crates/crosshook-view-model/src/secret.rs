//! [`Secret`]: a form value that must never reach logs or `Debug` output.

use std::fmt;

use zeroize::Zeroize;

/// A secret string (an API key such as the SteamGridDB key) held in form state.
///
/// `Debug` prints `Secret(<redacted>)` (or `Secret(<empty>)`), so a `{:?}` of a form, an
/// intent or an effect never shows the value, and there is no `Display`. Read it only where it
/// is used, with [`Secret::expose`]. Equality compares the values, so a form's dirty state works.
///
/// The buffer is zeroed on drop: every byte of the `String`'s capacity is overwritten before the
/// memory is freed, so the value does not linger in freed heap memory. A clone is an independent
/// copy, zeroed on its own drop. [`Secret::expose`] only borrows; a copy made from it (a `String`,
/// a widget's text buffer) is not covered and must never reach a log.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Drop for Secret {
    fn drop(&mut self) {
        // Writes zeros over the whole capacity (live bytes and spare capacity), then empties the
        // string, without reallocating.
        self.0.zeroize();
    }
}

impl Secret {
    /// Wraps `value`.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The secret value. Never pass it to a logger or a `format!` that may be logged.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Whether the value is empty.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            f.write_str("Secret(<empty>)")
        } else {
            f.write_str("Secret(<redacted>)")
        }
    }
}

impl From<String> for Secret {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for Secret {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::Secret;

    #[test]
    fn debug_never_shows_the_value() {
        let secret = Secret::new("sgdb-1234567890abcdef");
        let shown = format!("{secret:?} {secret:#?} {:?}", vec![secret.clone()]);
        assert!(!shown.contains("sgdb"), "{shown}");
        assert!(!shown.contains("1234567890abcdef"), "{shown}");
        assert_eq!(format!("{secret:?}"), "Secret(<redacted>)");
        assert_eq!(format!("{:?}", Secret::default()), "Secret(<empty>)");
    }

    #[test]
    fn equality_and_expose_use_the_value() {
        assert_eq!(Secret::from("a"), Secret::new(String::from("a")));
        assert_ne!(Secret::from("a"), Secret::from("b"));
        assert_eq!(Secret::from("key").expose(), "key");
        assert!(Secret::default().is_empty());
    }

    #[test]
    fn a_clone_outlives_the_dropped_original() {
        // Zeroing on drop must touch only the dropped value's own buffer.
        let original = Secret::new("sgdb-1234567890abcdef");
        let clone = original.clone();
        drop(original);
        assert_eq!(clone.expose(), "sgdb-1234567890abcdef");
    }
}
