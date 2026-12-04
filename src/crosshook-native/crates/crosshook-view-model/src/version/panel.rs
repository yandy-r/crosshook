//! The Trainer tab's version panel: the badge and snapshot of the shown
//! profile, the manual trainer-version field and "Mark as verified".
//!
//! Every set and acknowledge answer carries the generation of the profile it
//! was asked for, and every check its own sequence number, so a late answer
//! (for a profile the user left, or a check a newer one superseded) is
//! dropped. Without the metadata
//! store the panel shows no badge and disables both actions with
//! [`METADATA_UNAVAILABLE`] (nothing is called).

use super::model::{validate_trainer_version, VersionBadge, VersionCheck, VersionStatus};
use crate::{ServiceError, ServiceErrorKind, ViewModel};

/// Why the actions are disabled without the metadata store.
pub const METADATA_UNAVAILABLE: &str =
    "Version tracking needs the metadata database, which is unavailable.";
/// The acknowledge failure (a fixed sentence: the service text may carry details).
pub const ACKNOWLEDGE_FAILED: &str = "Could not mark this profile as verified. Try again.";
/// A failed check (a fixed sentence: the service text may carry paths).
pub const CHECK_FAILED: &str = "Version status could not be checked.";
/// A failed set that is not a validation error.
pub const SET_FAILED: &str = "Could not save the trainer version. Try again.";
/// The confirmation after a manual trainer version was stored.
pub const VERSION_SAVED: &str = "Trainer version saved.";
/// The confirmation after a change was acknowledged.
pub const VERIFIED: &str = "Marked as verified.";

/// The check of the shown profile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Check {
    #[default]
    Idle,
    Loading,
    Ready(VersionCheck),
    Failed(String),
}

/// A user action or a service answer.
#[derive(Clone, Debug, PartialEq)]
pub enum VersionIntent {
    /// Show `profile`; `metadata_available` is the store's state.
    Show {
        /// Profile name.
        profile: String,
        /// Whether the metadata store is available.
        metadata_available: bool,
    },
    /// Re-check the shown profile (a version scan finished, a game exited, the
    /// profile changed, or the bus lagged), keeping the current result shown.
    Refresh,
    /// A check finished.
    Checked {
        /// Sequence number of the check.
        seq: u64,
        /// Its result.
        result: Result<VersionCheck, ServiceError>,
    },
    /// The trainer version field changed.
    InputChanged(String),
    /// Store the field's version.
    Submit,
    /// The set finished.
    VersionSet {
        /// Generation the set was asked in.
        generation: u64,
        /// Its result.
        result: Result<(), ServiceError>,
    },
    /// Mark the change as verified.
    Acknowledge,
    /// The acknowledge finished.
    Acknowledged {
        /// Generation the acknowledge was asked in.
        generation: u64,
        /// Its result.
        result: Result<(), ServiceError>,
    },
}

/// A version service call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VersionEffect {
    /// `check_version_status` (its result carries the latest snapshot, which
    /// Classic's retired `get_version_snapshot` returned).
    Check {
        /// Profile name.
        name: String,
        /// Echoed by [`VersionIntent::Checked`].
        seq: u64,
    },
    /// `set_trainer_version`.
    SetVersion {
        /// Profile name.
        name: String,
        /// Validated, trimmed version.
        version: String,
        /// Echoed by [`VersionIntent::VersionSet`].
        generation: u64,
    },
    /// `acknowledge_version_change`.
    Acknowledge {
        /// Profile name.
        name: String,
        /// Echoed by [`VersionIntent::Acknowledged`].
        generation: u64,
    },
}

/// The panel's state.
#[derive(Clone, Debug, Default)]
pub struct VersionPanel {
    profile: Option<String>,
    available: bool,
    generation: u64,
    /// Newest check asked; only its answer applies.
    check_seq: u64,
    check: Check,
    refreshing: bool,
    input: String,
    input_error: Option<String>,
    setting: bool,
    acknowledging: bool,
    ack_error: Option<String>,
    /// A failure to raise once as an alert (the UI takes it).
    alert: Option<&'static str>,
    /// A profile whose version metadata this panel just wrote (the UI takes it to
    /// tell other screens: the service publishes no app event for these writes).
    written: Option<String>,
    notice: Option<&'static str>,
}

impl VersionPanel {
    /// The shown profile.
    pub fn profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    /// Whether the metadata store is available.
    pub fn available(&self) -> bool {
        self.available
    }

    /// Why the actions are disabled, if they are.
    pub fn disabled_reason(&self) -> Option<&'static str> {
        (!self.available).then_some(METADATA_UNAVAILABLE)
    }

    /// The last check, once one answered.
    pub fn check(&self) -> Option<&VersionCheck> {
        match &self.check {
            Check::Ready(check) => Some(check),
            _ => None,
        }
    }

    /// The status the badge shows; `None` hides it (no store, or no answer yet).
    pub fn status(&self) -> Option<VersionStatus> {
        self.available
            .then(|| self.check().map(VersionCheck::status))
            .flatten()
    }

    /// The badge kind; `None` hides it.
    pub fn badge(&self) -> Option<VersionBadge> {
        self.status().map(VersionStatus::badge)
    }

    /// A first check is running (nothing to show yet).
    pub fn loading(&self) -> bool {
        self.check == Check::Loading
    }

    /// A re-check runs behind the shown result.
    pub fn refreshing(&self) -> bool {
        self.refreshing
    }

    /// Why the last check failed.
    pub fn check_error(&self) -> Option<&str> {
        match &self.check {
            Check::Failed(message) => Some(message),
            _ => None,
        }
    }

    /// The trainer version field's text.
    pub fn input(&self) -> &str {
        &self.input
    }

    /// The field's validation or service error.
    pub fn input_error(&self) -> Option<&str> {
        self.input_error.as_deref()
    }

    /// A set is running.
    pub fn setting(&self) -> bool {
        self.setting
    }

    /// Whether Set is enabled.
    pub fn can_submit(&self) -> bool {
        self.available && self.profile.is_some() && !self.setting && !self.input.trim().is_empty()
    }

    /// Whether "Mark as verified" shows: the badge is a mismatch.
    pub fn shows_acknowledge(&self) -> bool {
        self.badge() == Some(VersionBadge::Mismatch)
    }

    /// An acknowledge is running.
    pub fn acknowledging(&self) -> bool {
        self.acknowledging
    }

    /// Why the last acknowledge failed.
    pub fn acknowledge_error(&self) -> Option<&str> {
        self.ack_error.as_deref()
    }

    /// Takes the alert raised by the last answer, if any (shown once, as a toast).
    pub fn take_alert(&mut self) -> Option<&'static str> {
        self.alert.take()
    }

    /// Takes the profile a set or acknowledge just wrote, if any.
    pub fn take_written(&mut self) -> Option<String> {
        self.written.take()
    }

    /// The last success confirmation.
    pub fn notice(&self) -> Option<&'static str> {
        self.notice
    }

    fn check_effect(&mut self) -> Vec<VersionEffect> {
        match (&self.profile, self.available) {
            (Some(name), true) => {
                self.check_seq += 1;
                vec![VersionEffect::Check {
                    name: name.clone(),
                    seq: self.check_seq,
                }]
            }
            _ => Vec::new(),
        }
    }

    fn show(&mut self, profile: String, available: bool) -> Vec<VersionEffect> {
        let profile = profile.trim().to_owned();
        if profile.is_empty()
            || (self.profile.as_deref() == Some(profile.as_str()) && self.available == available)
        {
            return Vec::new();
        }
        *self = Self {
            generation: self.generation + 1,
            check_seq: self.check_seq,
            profile: Some(profile),
            available,
            ..Self::default()
        };
        if available {
            self.check = Check::Loading;
        }
        self.check_effect()
    }

    fn refresh(&mut self) -> Vec<VersionEffect> {
        // A newer check supersedes one in flight, which may predate the change.
        let effects = self.check_effect();
        if !effects.is_empty() {
            if matches!(self.check, Check::Ready(_)) {
                self.refreshing = true;
            } else {
                self.check = Check::Loading;
            }
        }
        effects
    }

    /// The store went away mid-session: hide the badge and disable the actions.
    fn note_unavailable(&mut self, error: &ServiceError) -> bool {
        if error.kind == ServiceErrorKind::Unavailable {
            self.available = false;
            return true;
        }
        false
    }

    fn checked(&mut self, result: Result<VersionCheck, ServiceError>) {
        self.refreshing = false;
        match result {
            Ok(check) => self.check = Check::Ready(check),
            Err(error) => {
                if !self.note_unavailable(&error) && !matches!(self.check, Check::Ready(_)) {
                    self.check = Check::Failed(CHECK_FAILED.to_owned());
                }
            }
        }
    }

    fn submit(&mut self) -> Vec<VersionEffect> {
        if !self.can_submit() {
            return Vec::new();
        }
        let Some(name) = self.profile.clone() else {
            return Vec::new();
        };
        match validate_trainer_version(&self.input) {
            Err(message) => {
                self.input_error = Some(message);
                Vec::new()
            }
            Ok(version) => {
                self.input_error = None;
                self.notice = None;
                self.setting = true;
                vec![VersionEffect::SetVersion {
                    name,
                    version,
                    generation: self.generation,
                }]
            }
        }
    }

    fn version_set(&mut self, result: Result<(), ServiceError>) -> Vec<VersionEffect> {
        self.setting = false;
        match result {
            Ok(()) => {
                self.input.clear();
                self.notice = Some(VERSION_SAVED);
                self.written = self.profile.clone();
                self.refresh()
            }
            Err(error) => {
                if !self.note_unavailable(&error) {
                    // Only a validation message is meant for the user verbatim.
                    self.input_error = Some(match error.kind {
                        ServiceErrorKind::Validation { .. } => error.message,
                        _ => SET_FAILED.to_owned(),
                    });
                }
                Vec::new()
            }
        }
    }

    fn acknowledge(&mut self) -> Vec<VersionEffect> {
        if !self.shows_acknowledge() || self.acknowledging {
            return Vec::new();
        }
        let Some(name) = self.profile.clone() else {
            return Vec::new();
        };
        self.acknowledging = true;
        self.ack_error = None;
        self.notice = None;
        vec![VersionEffect::Acknowledge {
            name,
            generation: self.generation,
        }]
    }

    fn acknowledged(&mut self, result: Result<(), ServiceError>) -> Vec<VersionEffect> {
        self.acknowledging = false;
        match result {
            Ok(()) => {
                // The service set the latest snapshot to matched: clear the badge
                // now, then re-read it.
                if let Check::Ready(check) = &mut self.check {
                    if let Some(snapshot) = &mut check.snapshot {
                        snapshot.status = VersionStatus::Matched;
                    }
                }
                self.notice = Some(VERIFIED);
                self.written = self.profile.clone();
                self.refresh()
            }
            Err(error) => {
                if !self.note_unavailable(&error) {
                    self.ack_error = Some(ACKNOWLEDGE_FAILED.to_owned());
                    self.alert = Some(ACKNOWLEDGE_FAILED);
                }
                Vec::new()
            }
        }
    }
}

impl ViewModel for VersionPanel {
    type Intent = VersionIntent;
    type Effect = VersionEffect;

    fn reduce(&mut self, intent: VersionIntent) -> Vec<VersionEffect> {
        match intent {
            VersionIntent::Show {
                profile,
                metadata_available,
            } => self.show(profile, metadata_available),
            VersionIntent::Refresh => self.refresh(),
            VersionIntent::Checked { seq, result } => {
                if seq == self.check_seq {
                    self.checked(result);
                }
                Vec::new()
            }
            VersionIntent::InputChanged(text) => {
                // Controls may echo the same text (on Enter or blur): only an
                // edit clears the error and the confirmation.
                if text == self.input {
                    return Vec::new();
                }
                self.input = text;
                self.input_error = None;
                self.notice = None;
                Vec::new()
            }
            VersionIntent::Submit => self.submit(),
            VersionIntent::VersionSet { generation, result } => {
                if generation != self.generation {
                    return Vec::new();
                }
                self.version_set(result)
            }
            VersionIntent::Acknowledge => self.acknowledge(),
            VersionIntent::Acknowledged { generation, result } => {
                if generation != self.generation {
                    return Vec::new();
                }
                self.acknowledged(result)
            }
        }
    }
}

#[cfg(test)]
mod tests;
