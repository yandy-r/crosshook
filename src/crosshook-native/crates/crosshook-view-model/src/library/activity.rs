//! Seven local calendar days of launch activity. The bridge supplies the local dates
//! for its clock and history timestamps, so the reducer never reads the clock or TZ.

use chrono::{Datelike, Days, NaiveDate};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// A calendar date and its launch count.
pub struct ActivityDay {
    /// Local date represented by the bucket.
    pub date: NaiveDate,
    /// Number of launches starting on this date.
    pub launches: usize,
}

impl ActivityDay {
    /// English short weekday, independent of locale.
    pub fn weekday(self) -> &'static str {
        match self.date.weekday() {
            chrono::Weekday::Mon => "Mon",
            chrono::Weekday::Tue => "Tue",
            chrono::Weekday::Wed => "Wed",
            chrono::Weekday::Thu => "Thu",
            chrono::Weekday::Fri => "Fri",
            chrono::Weekday::Sat => "Sat",
            chrono::Weekday::Sun => "Sun",
        }
    }
}

/// Counts dates in the inclusive seven-day window ending on the supplied local day.
pub fn activity_days(
    today: NaiveDate,
    dates: impl IntoIterator<Item = NaiveDate>,
) -> [ActivityDay; 7] {
    let mut days = std::array::from_fn(|i| ActivityDay {
        date: today
            .checked_sub_days(Days::new(6 - i as u64))
            .unwrap_or(today),
        launches: 0,
    });
    for date in dates {
        let ago = today.signed_duration_since(date).num_days();
        if (0..=6).contains(&ago) {
            days[6 - ago as usize].launches += 1;
        }
    }
    days
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;

    fn date(iso: &str) -> NaiveDate {
        DateTime::parse_from_rfc3339(iso).unwrap().date_naive()
    }

    #[test]
    fn keeps_local_midnight_boundaries_across_spring_forward_and_fall_back() {
        for [before_midnight, midnight, repeated_or_skipped_hour, today] in [
            [
                "2026-03-07T23:59:59-05:00",
                "2026-03-08T00:00:00-05:00",
                "2026-03-08T03:00:00-04:00",
                "2026-03-09T00:00:00-04:00",
            ],
            [
                "2026-10-31T23:59:59-04:00",
                "2026-11-01T00:00:00-04:00",
                "2026-11-01T01:00:00-05:00",
                "2026-11-02T00:00:00-05:00",
            ],
        ] {
            let result = activity_days(
                date(today),
                [before_midnight, midnight, repeated_or_skipped_hour, today].map(date),
            );
            assert_eq!(result.map(|day| day.launches), [0, 0, 0, 0, 1, 2, 1]);
            assert_eq!(
                result.map(ActivityDay::weekday),
                ["Tue", "Wed", "Thu", "Fri", "Sat", "Sun", "Mon"]
            );
        }
    }

    #[test]
    fn empty_and_out_of_range_days_are_zero() {
        let today = date("2026-03-09T00:00:00-04:00");
        assert_eq!(activity_days(today, []).map(|day| day.launches), [0; 7]);
        let old = date("2026-03-02T23:59:59-05:00");
        let future = date("2026-03-10T00:00:00-04:00");
        assert_eq!(
            activity_days(today, [old, today, today, future]).map(|day| day.launches),
            [0, 0, 0, 0, 0, 0, 2]
        );
    }
}
