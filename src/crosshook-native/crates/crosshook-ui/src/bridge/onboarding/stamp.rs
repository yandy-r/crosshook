//! The date-and-time labels the wizard shows next to a readiness snapshot.
//!
//! Both are formatted off the UI thread (inside the port's `run_on` work), so
//! no clock or locale lookup happens on a UI update. The label is the
//! locale's date and time in the local time zone ([`format_timestamp_datetime`]),
//! not just a time of day.

use chrono::Local;

use crate::format::{format_timestamp, format_timestamp_datetime, FormatLocale};

/// The label of the moment a live probe finished.
pub(super) fn probe_label() -> String {
    format_timestamp_datetime(&Local::now(), &FormatLocale::from_environment())
}

/// The label of a persisted RFC3339 stamp. `None` for a blank stamp; a stamp
/// that does not parse is shown as stored.
pub(super) fn cached_label(stamp: &str, locale: &FormatLocale) -> Option<String> {
    (!stamp.trim().is_empty()).then(|| format_timestamp(Some(stamp), locale))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_stamp_has_no_label() {
        let locale = FormatLocale::default();
        assert_eq!(cached_label("", &locale), None);
        assert_eq!(cached_label("  \t", &locale), None);
    }

    #[test]
    fn an_unparsable_stamp_is_shown_as_stored() {
        assert_eq!(
            cached_label("yesterday-ish", &FormatLocale::default()).as_deref(),
            Some("yesterday-ish")
        );
    }

    #[test]
    fn an_rfc3339_stamp_becomes_a_local_date_and_time() {
        let label = cached_label("2026-12-02T10:42:00Z", &FormatLocale::default())
            .expect("a valid stamp has a label");
        // Whatever the local zone, the instant falls in early December 2026.
        assert!(
            label.starts_with("12/") && label.contains("2026"),
            "{label}"
        );
        assert!(label.ends_with("AM") || label.ends_with("PM"), "{label}");
        assert_ne!(label, "2026-12-02T10:42:00Z");
    }

    #[test]
    fn the_probe_label_is_a_date_and_time() {
        let label = probe_label();
        assert!(!label.trim().is_empty());
        assert!(label.chars().any(|c| c.is_ascii_digit()), "{label}");
    }
}
