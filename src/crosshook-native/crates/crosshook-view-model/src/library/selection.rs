//! Inspector selection and asynchronous read state. Request ids prevent old replies
//! from applying after selection changes, including A → B → A.

use super::activity::{activity_days, ActivityDay};
use crate::hero::{HeroHealth, HeroProfile};
use crate::{ServiceError, ViewModel};
use chrono::NaiveDate;

#[derive(Debug, Clone, PartialEq, Eq)]
/// A launch-history row prepared for display.
pub struct LaunchRow {
    /// Formatted local start time.
    pub started: String,
    /// Formatted local finish time when known.
    pub finished: Option<String>,
    /// Calendar date of the launch in the user’s time zone.
    pub local_date: Option<NaiveDate>,
    /// Recorded launch status.
    pub status: String,
    /// Recorded launch method.
    pub method: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The selected profile’s launch history and activity buckets.
pub struct History {
    /// Activity from oldest day to today, including empty days.
    pub days: [ActivityDay; 7],
    /// History ordered newest first.
    pub rows: Vec<LaunchRow>,
}

impl History {
    /// Builds history with today supplied by the caller’s clock.
    pub fn new(today: NaiveDate, rows: Vec<LaunchRow>) -> Self {
        let days = activity_days(today, rows.iter().filter_map(|row| row.local_date));
        Self { days, rows }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// Profile facts and health, which can fail independently.
pub struct Details {
    /// Loaded profile facts.
    pub profile: Result<HeroProfile, ServiceError>,
    /// Loaded profile health.
    pub health: Result<HeroHealth, ServiceError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// Selection changes and replies to rail reads.
pub enum Intent {
    /// Select a profile, or clear the inspector.
    Select(Option<String>),
    /// Re-read profile facts and health.
    RefreshDetails,
    /// The named game finished, so its history may have changed.
    SessionExited(String),
    /// The ultrawide rail became visible.
    ContextShown,
    /// Host readiness result from the first context-rail read.
    ReadinessLoaded(Result<Readiness, ServiceError>),
    /// Re-read both lanes after a missed app event.
    Resync,
    /// Profile and health results with their request token.
    DetailsLoaded(u64, Box<Details>),
    /// History result with its request token.
    HistoryLoaded(u64, Result<History, ServiceError>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// Service reads requested by the selected-profile model.
pub enum Effect {
    /// Reads the current host readiness snapshot.
    LoadReadiness,
    /// Reads profile facts and health.
    LoadDetails {
        /// Selected profile name.
        name: String,
        /// Request token echoed by the reply.
        token: u64,
    },
    /// Reads launch history.
    LoadHistory {
        /// Selected profile name.
        name: String,
        /// Request token echoed by the reply.
        token: u64,
    },
}

#[derive(Debug, Default)]
/// The selected profile and its independently refreshed rail data.
pub struct Selection {
    name: Option<String>,
    details_token: u64,
    history_token: u64,
    readiness_requested: bool,
    /// Latest host readiness once the ultrawide rail is shown.
    pub readiness: Option<Result<Readiness, ServiceError>>,
    /// Latest details, absent until the selection’s first reply.
    pub details: Option<Box<Details>>,
    /// Latest history, absent until the selection’s first reply.
    pub history: Option<Result<History, ServiceError>>,
}

impl Selection {
    /// Currently selected profile name.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
    fn refresh_details(&mut self) -> Option<Effect> {
        let name = self.name.clone()?;
        self.details_token += 1;
        Some(Effect::LoadDetails {
            name,
            token: self.details_token,
        })
    }

    fn refresh_history(&mut self) -> Option<Effect> {
        let name = self.name.clone()?;
        self.history_token += 1;
        Some(Effect::LoadHistory {
            name,
            token: self.history_token,
        })
    }
}

impl ViewModel for Selection {
    type Intent = Intent;
    type Effect = Effect;

    fn reduce(&mut self, intent: Intent) -> Vec<Effect> {
        match intent {
            Intent::ContextShown if !self.readiness_requested => {
                self.readiness_requested = true;
                vec![Effect::LoadReadiness]
            }
            Intent::ReadinessLoaded(result) => {
                self.readiness = Some(result);
                Vec::new()
            }
            Intent::Select(name) if name != self.name => {
                self.name = name;
                self.details = None;
                self.history = None;
                [self.refresh_details(), self.refresh_history()]
                    .into_iter()
                    .flatten()
                    .collect()
            }
            Intent::Resync => [self.refresh_details(), self.refresh_history()]
                .into_iter()
                .flatten()
                .collect(),
            Intent::RefreshDetails => self.refresh_details().into_iter().collect(),
            Intent::SessionExited(name) if self.name.as_deref() == Some(&name) => {
                self.refresh_history().into_iter().collect()
            }
            Intent::DetailsLoaded(token, details)
                if token == self.details_token && self.name.is_some() =>
            {
                self.details = Some(details);
                Vec::new()
            }
            Intent::HistoryLoaded(token, history)
                if token == self.history_token && self.name.is_some() =>
            {
                self.history = Some(history);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
}

/// Host readiness counts from the existing app readiness service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Readiness {
    /// Number of host checks.
    pub total: usize,
    /// Number of critical failures.
    pub critical_failures: usize,
    /// Number of warnings.
    pub warnings: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Script;

    #[test]
    fn refreshes_history_only_for_the_selected_session_and_rejects_stale_replies() {
        let effects = |name: &str, token| {
            [
                Effect::LoadDetails {
                    name: name.into(),
                    token,
                },
                Effect::LoadHistory {
                    name: name.into(),
                    token,
                },
            ]
        };
        let history = History::new(NaiveDate::from_ymd_opt(2026, 3, 9).unwrap(), vec![]);
        let _ = Script::new(Selection::default())
            .step(Intent::ContextShown, [Effect::LoadReadiness])
            .step(Intent::ContextShown, [])
            .step(Intent::Select(Some("A".into())), effects("A", 1))
            .step(Intent::SessionExited("B".into()), [])
            .step(Intent::Select(Some("B".into())), effects("B", 2))
            .step(Intent::Select(Some("A".into())), effects("A", 3))
            .step(
                Intent::SessionExited("A".into()),
                [Effect::LoadHistory {
                    name: "A".into(),
                    token: 4,
                }],
            )
            .step(Intent::HistoryLoaded(1, Ok(history.clone())), [])
            .step(Intent::HistoryLoaded(3, Ok(history.clone())), [])
            .assert_state(|state| assert!(state.history.is_none()))
            .step(Intent::HistoryLoaded(4, Ok(history)), [])
            .assert_state(|state| assert!(state.history.is_some()));
    }
}
