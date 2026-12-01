//! Classic-compatible display formatting.
//!
//! Relative-time text and byte sizes are locale-independent in Classic and are ported literally.
//! Dates and times use chrono's glibc-derived locale data; en-US has explicit layouts matching
//! JavaScript `Intl` fixtures. No process-global locale or timezone is mutated.

use chrono::{DateTime, FixedOffset, Local, Locale, NaiveDate, TimeZone, Utc};

const DAY_MS: f64 = 86_400_000.0;
const DEFAULT_LOCALE: &str = "en_US";

/// A validated chrono locale plus its normalized environment identifier.
#[derive(Debug, Clone)]
pub struct FormatLocale {
    id: String,
    chrono: Locale,
}

impl Default for FormatLocale {
    fn default() -> Self {
        Self::parse(DEFAULT_LOCALE)
    }
}

impl FormatLocale {
    /// Parses POSIX (`en_US.UTF-8`) or BCP-47-like (`en-US`) input, falling back to en-US.
    pub fn parse(input: &str) -> Self {
        let input = input.trim();
        let without_codeset = input.split('.').next().unwrap_or_default();
        let normalized = without_codeset.replace('-', "_");
        if normalized.is_empty() || normalized == "C" || normalized == "POSIX" {
            return Self {
                id: "en-US".to_owned(),
                chrono: Locale::en_US,
            };
        }
        match normalized.parse::<Locale>() {
            Ok(chrono) => {
                let id = if chrono == Locale::en_US {
                    "en-US".to_owned()
                } else {
                    normalized.replace('_', "-")
                };
                Self { id, chrono }
            }
            Err(_) => Self {
                id: "en-US".to_owned(),
                chrono: Locale::en_US,
            },
        }
    }

    /// Reads the process locale using POSIX precedence: LC_ALL, LC_TIME, then LANG.
    pub fn from_environment() -> Self {
        locale_from_env_with(
            std::env::var("LC_ALL").ok().as_deref(),
            std::env::var("LC_TIME").ok().as_deref(),
            std::env::var("LANG").ok().as_deref(),
        )
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    fn is_en_us(&self) -> bool {
        self.chrono == Locale::en_US
    }
}

/// Injectable environment resolver used by [`FormatLocale::from_environment`].
pub fn locale_from_env_with(
    lc_all: Option<&str>,
    lc_time: Option<&str>,
    lang: Option<&str>,
) -> FormatLocale {
    let selected = [lc_all, lc_time, lang]
        .into_iter()
        .flatten()
        .find(|value| !value.trim().is_empty())
        .unwrap_or(DEFAULT_LOCALE);
    FormatLocale::parse(selected)
}

/// Classic's `formatRelativeTime`, with an explicit clock for deterministic tests.
pub fn format_relative_time(value: &str, now: DateTime<FixedOffset>) -> String {
    let Some(then) = parse_iso(value) else {
        return "Invalid date".to_owned();
    };
    let elapsed = now.signed_duration_since(then).num_milliseconds() as f64;
    let days = (elapsed / DAY_MS).floor() as i64;
    match days {
        i64::MIN..=0 => "today".to_owned(),
        1 => "yesterday".to_owned(),
        2..=6 => format!("{days} days ago"),
        7..=29 => {
            let weeks = days / 7;
            format!("{weeks} week{} ago", if weeks == 1 { "" } else { "s" })
        }
        _ => {
            let months = days / 30;
            format!("{months} month{} ago", if months == 1 { "" } else { "s" })
        }
    }
}

/// Classic's settings byte formatter: binary units, TiB cap and threshold-based decimals.
pub fn format_bytes(value: f64) -> String {
    if !value.is_finite() || value <= 0.0 {
        return "0 B".to_owned();
    }
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut current = value;
    let mut unit = 0;
    while current >= 1024.0 && unit < UNITS.len() - 1 {
        current /= 1024.0;
        unit += 1;
    }
    let decimals: usize = if current >= 100.0 {
        0
    } else if current >= 10.0 {
        1
    } else {
        2
    };
    // Classic uses JavaScript `toFixed`: positive exact ties round upward, not half-to-even.
    // Binary-unit inputs make those ties exactly representable (for example 10.25 KiB).
    let factor = 10f64.powi(decimals as i32);
    let rounded = (current * factor).round() / factor;
    format!("{rounded:.decimals$} {}", UNITS[unit])
}

/// Protonup's optional variant: absent, non-finite and non-positive values have no caption.
pub fn format_optional_bytes(value: Option<f64>) -> Option<String> {
    value
        .filter(|value| value.is_finite() && *value > 0.0)
        .map(format_bytes)
}

/// Formats an ISO date/timestamp as Classic's UTC release date (`Apr 10, 2025`).
pub fn format_release_date(value: Option<&str>, locale: &FormatLocale) -> Option<String> {
    let value = value.filter(|value| !value.is_empty())?;
    let parsed = parse_iso(value)?.with_timezone(&Utc);
    Some(format_release_datetime(&parsed, locale))
}

pub fn format_release_datetime<Tz: TimeZone>(value: &DateTime<Tz>, locale: &FormatLocale) -> String
where
    Tz::Offset: std::fmt::Display,
{
    if locale.is_en_us() {
        value.format("%b %-d, %Y").to_string()
    } else {
        value
            .format_localized("%-d %b %Y", locale.chrono)
            .to_string()
    }
}

/// Classic's settings timestamp wrapper. Valid values convert to the process's local timezone.
pub fn format_timestamp(value: Option<&str>, locale: &FormatLocale) -> String {
    let Some(value) = value.filter(|value| !value.is_empty()) else {
        return "Unknown".to_owned();
    };
    let Some(parsed) = parse_iso(value) else {
        return value.to_owned();
    };
    format_timestamp_datetime(&parsed.with_timezone(&Local), locale)
}

pub fn format_timestamp_datetime<Tz: TimeZone>(
    value: &DateTime<Tz>,
    locale: &FormatLocale,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    if locale.is_en_us() {
        value.format("%-m/%-d/%Y, %-I:%M:%S %p").to_string()
    } else {
        value.format_localized("%x, %X", locale.chrono).to_string()
    }
}

pub fn format_short_datetime<Tz: TimeZone>(value: &DateTime<Tz>, locale: &FormatLocale) -> String
where
    Tz::Offset: std::fmt::Display,
{
    if locale.is_en_us() {
        value.format("%-m/%-d/%y, %-I:%M %p").to_string()
    } else {
        value.format_localized("%x, %R", locale.chrono).to_string()
    }
}

pub fn format_exact_datetime<Tz: TimeZone>(value: &DateTime<Tz>, locale: &FormatLocale) -> String
where
    Tz::Offset: std::fmt::Display,
{
    if locale.is_en_us() {
        value.format("%b %-d, %Y, %I:%M %p").to_string()
    } else {
        value
            .format_localized("%-d %b %Y, %R", locale.chrono)
            .to_string()
    }
}

fn parse_iso(value: &str) -> Option<DateTime<FixedOffset>> {
    if let Ok(value) = DateTime::parse_from_rfc3339(value) {
        return Some(value);
    }
    let date = NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()?;
    let utc = FixedOffset::east_opt(0)?;
    Some(utc.from_utc_datetime(&date.and_hms_opt(0, 0, 0)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn iso(value: &str) -> DateTime<FixedOffset> {
        parse_iso(value).unwrap()
    }

    #[test]
    fn locale_resolution_uses_posix_precedence_and_en_us_fallback() {
        assert_eq!(FormatLocale::parse("en_US.UTF-8").id(), "en-US");
        assert_eq!(FormatLocale::parse("en-US").id(), "en-US");
        for invalid in ["", "C", "C.UTF-8", "POSIX", "not_a_locale!!"] {
            assert_eq!(FormatLocale::parse(invalid).id(), "en-US", "{invalid}");
        }
        assert_eq!(FormatLocale::parse("de_DE.UTF-8").chrono, Locale::de_DE);
        assert_eq!(
            locale_from_env_with(
                Some("de_DE.UTF-8"),
                Some("en_US.UTF-8"),
                Some("fr_FR.UTF-8")
            )
            .chrono,
            Locale::de_DE
        );
        assert_eq!(
            locale_from_env_with(None, Some("fr_FR.UTF-8"), Some("de_DE.UTF-8")).chrono,
            Locale::fr_FR
        );
        assert_eq!(
            locale_from_env_with(None, None, Some("es_ES.UTF-8")).chrono,
            Locale::es_ES
        );
        assert_eq!(locale_from_env_with(None, None, None).id(), "en-US");
    }

    #[test]
    fn bytes_match_classic_boundaries_and_the_tib_cap() {
        for (value, expected) in [
            (0.0, "0 B"),
            (-1.0, "0 B"),
            (f64::NAN, "0 B"),
            (f64::INFINITY, "0 B"),
            (1023.0, "1023 B"),
            (1024.0, "1.00 KiB"),
            (1536.0, "1.50 KiB"),
            (9999.0, "9.76 KiB"),
            (10240.0, "10.0 KiB"),
            (10496.0, "10.3 KiB"),
            (102912.0, "101 KiB"),
            (1048575.0, "1024 KiB"),
            (1048576.0, "1.00 MiB"),
            (1024f64.powi(4), "1.00 TiB"),
            (2.0 * 1024f64.powi(4), "2.00 TiB"),
            (1024f64.powi(5), "1024 TiB"),
            (2.0 * 1024f64.powi(5), "2048 TiB"),
        ] {
            assert_eq!(format_bytes(value), expected, "{value}");
        }
        assert_eq!(format_optional_bytes(None), None);
        assert_eq!(format_optional_bytes(Some(0.0)), None);
        assert_eq!(format_optional_bytes(Some(f64::NAN)), None);
        assert_eq!(
            format_optional_bytes(Some(1024.0)).as_deref(),
            Some("1.00 KiB")
        );
    }

    #[test]
    fn relative_time_matches_classic_boundaries() {
        let now = iso("2026-01-01T00:00:00Z");
        for (milliseconds, expected) in [
            (23 * 3_600_000 + 59 * 60_000, "today"),
            (86_400_000, "yesterday"),
            (6 * 86_400_000, "6 days ago"),
            (7 * 86_400_000, "1 week ago"),
            (13 * 86_400_000, "1 week ago"),
            (14 * 86_400_000, "2 weeks ago"),
            (29 * 86_400_000, "4 weeks ago"),
            (30 * 86_400_000, "1 month ago"),
            (59 * 86_400_000, "1 month ago"),
            (60 * 86_400_000, "2 months ago"),
            (364 * 86_400_000, "12 months ago"),
            (400 * 86_400_000, "13 months ago"),
            (-86_400_000, "today"),
        ] {
            let then = now - Duration::milliseconds(milliseconds);
            assert_eq!(
                format_relative_time(&then.to_rfc3339(), now),
                expected,
                "{milliseconds}"
            );
        }
        assert_eq!(format_relative_time("not-a-date", now), "Invalid date");
    }

    #[test]
    fn en_us_dates_and_times_match_intl_fixtures() {
        let locale = FormatLocale::default();
        let value = iso("2025-04-10T15:24:00Z").with_timezone(&Utc);
        assert_eq!(format_release_datetime(&value, &locale), "Apr 10, 2025");
        assert_eq!(
            format_timestamp_datetime(&value, &locale),
            "4/10/2025, 3:24:00 PM"
        );
        assert_eq!(format_short_datetime(&value, &locale), "4/10/25, 3:24 PM");
        assert_eq!(
            format_exact_datetime(&value, &locale),
            "Apr 10, 2025, 03:24 PM"
        );
        assert_eq!(
            format_release_date(Some("2025-04-10"), &locale).as_deref(),
            Some("Apr 10, 2025")
        );
        assert_eq!(format_release_date(Some("bad"), &locale), None);
        assert_eq!(format_release_date(None, &locale), None);
        assert_eq!(format_timestamp(None, &locale), "Unknown");
        assert_eq!(format_timestamp(Some("bad"), &locale), "bad");
    }

    #[test]
    fn non_english_dates_use_chrono_locale_data() {
        let locale = FormatLocale::parse("de_DE.UTF-8");
        let value = iso("2025-04-10T15:24:00Z");
        assert_eq!(format_release_datetime(&value, &locale), "10 Apr 2025");
        assert_eq!(format_short_datetime(&value, &locale), "10.04.2025, 15:24");
    }
}
