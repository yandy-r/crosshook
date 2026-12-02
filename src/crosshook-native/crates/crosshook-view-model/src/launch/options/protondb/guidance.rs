//! The ProtonDB card's state: the lookup and the suggestions (newest request
//! wins), the accept busy flag and error, the pending overwrite with its
//! per-key choices, the status line, and the Copy labels.
//!
//! Classic keeps these in `useProtonDbLookup`, `useProtonDbSuggestions`,
//! `useProtonDbApply` and the card's own state. Every change goes through
//! [`crate::ViewModel::reduce`]: the screen runs the calls and the timers it
//! returns ([`ProtonDbEffect`]) and feeds their results back as
//! [`ProtonDbIntent`]s.

use std::collections::BTreeMap;

use super::super::steam_options::CopyLabel;
use super::super::EnvVarRecord;
use super::merge::{merge_env_group, EnvConflict};
use super::{LookupResult, LookupState, RecommendationGroup, SuggestionSet};
use crate::ServiceError;

mod intent;

pub use intent::{ProtonDbEffect, ProtonDbIntent};

/// How long a status line stays (`STATUS_AUTO_CLEAR_MS`).
pub const STATUS_HOLD_MS: u64 = 4_000;

/// One conflict's choice in the overwrite confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverwriteResolution {
    /// Keep the profile's value (the default).
    #[default]
    KeepCurrent,
    /// Use ProtonDB's value.
    UseSuggestion,
}

/// The overwrite confirmation of one group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingOverwrite {
    /// The group being applied.
    pub group: RecommendationGroup,
    /// Its card key (for "Applying…").
    pub group_key: String,
    /// Its conflicting variables.
    pub conflicts: Vec<EnvConflict>,
    /// The choice per conflicting key.
    pub resolutions: BTreeMap<String, OverwriteResolution>,
}

impl PendingOverwrite {
    /// The keys whose suggestion the user chose to use, in conflict order.
    #[must_use]
    pub fn overwrite_keys(&self) -> Vec<String> {
        self.conflicts
            .iter()
            .filter(|conflict| {
                self.resolutions.get(&conflict.key) == Some(&OverwriteResolution::UseSuggestion)
            })
            .map(|conflict| conflict.key.clone())
            .collect()
    }
}

/// The ProtonDB card of the shown profile.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProtonDbGuidance {
    profile: Option<String>,
    /// Bumped whenever the shown profile or app id changes.
    session: u64,
    app_id: String,
    lookup: LookupResult,
    loading: bool,
    lookup_generation: u64,
    suggestions: Option<SuggestionSet>,
    suggestions_generation: u64,
    /// Suggestions asked for while a lookup ran: they load once it lands,
    /// so they derive from what it cached.
    suggestions_after_lookup: bool,
    accept_pending: bool,
    accept_error: Option<String>,
    pending_overwrite: Option<PendingOverwrite>,
    applying_group: Option<String>,
    status: Option<String>,
    status_token: u64,
    copy_labels: BTreeMap<String, (CopyLabel, u64)>,
    copy_token: u64,
}

impl ProtonDbGuidance {
    /// The profile shown.
    #[must_use]
    pub fn profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    /// The shown profile's session: an apply or accept started in another
    /// one is dropped when it finishes.
    #[must_use]
    pub const fn session(&self) -> u64 {
        self.session
    }

    /// The trimmed Steam App ID shown.
    #[must_use]
    pub fn app_id(&self) -> &str {
        &self.app_id
    }

    /// The lookup result shown.
    #[must_use]
    pub fn lookup(&self) -> &LookupResult {
        &self.lookup
    }

    /// Whether a lookup runs.
    #[must_use]
    pub const fn is_loading(&self) -> bool {
        self.loading
    }

    /// The suggestions, once loaded.
    #[must_use]
    pub fn suggestions(&self) -> Option<&SuggestionSet> {
        self.suggestions.as_ref()
    }

    /// Whether an accept runs (its buttons are disabled).
    #[must_use]
    pub const fn accept_pending(&self) -> bool {
        self.accept_pending
    }

    /// The last accept's error.
    #[must_use]
    pub fn accept_error(&self) -> Option<&str> {
        self.accept_error.as_deref()
    }

    /// The open overwrite confirmation.
    #[must_use]
    pub fn pending_overwrite(&self) -> Option<&PendingOverwrite> {
        self.pending_overwrite.as_ref()
    }

    /// The key of the group being applied ("Applying…").
    #[must_use]
    pub fn applying_group(&self) -> Option<&str> {
        self.applying_group.as_deref()
    }

    /// The status line.
    #[must_use]
    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    /// The Copy label of item `key` (default "Copy").
    #[must_use]
    pub fn copy_label(&self, key: &str) -> Option<CopyLabel> {
        self.copy_labels.get(key).map(|(label, _)| *label)
    }

    fn set_app_id(&mut self, app_id: &str) -> bool {
        let app_id = app_id.trim();
        if app_id == self.app_id {
            return false;
        }
        let lookup_generation = self.lookup_generation + 1;
        let suggestions_generation = self.suggestions_generation + 1;
        let status_token = self.status_token + 1;
        let copy_token = self.copy_token + 1;
        *self = Self {
            profile: self.profile.take(),
            session: self.session,
            app_id: app_id.to_owned(),
            lookup_generation,
            suggestions_generation,
            status_token,
            copy_token,
            ..Self::default()
        };
        true
    }

    /// A lookup starts (none without an app id); the shown data stays while
    /// it loads.
    fn begin_lookup(&mut self, force: bool) -> Vec<ProtonDbEffect> {
        if self.app_id.is_empty() {
            return Vec::new();
        }
        self.lookup_generation += 1;
        self.loading = true;
        self.lookup.state = LookupState::Loading;
        vec![ProtonDbEffect::Lookup {
            generation: self.lookup_generation,
            app_id: self.app_id.clone(),
            force,
        }]
    }

    fn finish_lookup(
        &mut self,
        generation: u64,
        result: Result<LookupResult, ServiceError>,
    ) -> Vec<ProtonDbEffect> {
        if generation != self.lookup_generation {
            return Vec::new();
        }
        self.loading = false;
        self.lookup = result.unwrap_or(LookupResult {
            state: LookupState::Unavailable,
            cache: None,
            snapshot: None,
        });
        if std::mem::take(&mut self.suggestions_after_lookup) {
            return self.begin_suggestions();
        }
        Vec::new()
    }

    /// Another profile of the same app: what was shown for the old one goes.
    fn switch_profile(&mut self) {
        // The reload that follows outdates the old profile's request.
        self.suggestions = None;
        self.accept_pending = false;
        self.accept_error = None;
        self.pending_overwrite = None;
        self.applying_group = None;
        self.status = None;
        self.status_token += 1;
    }

    fn show(&mut self, profile: Option<String>, app_id: &str) -> Vec<ProtonDbEffect> {
        let profile_changed = profile != self.profile;
        self.profile = profile;
        if self.set_app_id(app_id) {
            self.session += 1;
            let mut effects = self.begin_lookup(false);
            effects.extend(self.begin_suggestions());
            return effects;
        }
        if !profile_changed {
            return Vec::new();
        }
        self.session += 1;
        self.switch_profile();
        self.begin_suggestions()
    }

    /// Asks for the suggestions; any older request is outdated, even when
    /// none can start (no profile or app id) or one waits for the lookup.
    fn begin_suggestions(&mut self) -> Vec<ProtonDbEffect> {
        self.suggestions_generation += 1;
        let Some(profile) = self.profile.clone() else {
            return Vec::new();
        };
        if self.app_id.is_empty() {
            return Vec::new();
        }
        if self.loading {
            self.suggestions_after_lookup = true;
            return Vec::new();
        }
        vec![ProtonDbEffect::LoadSuggestions {
            generation: self.suggestions_generation,
            app_id: self.app_id.clone(),
            profile,
        }]
    }

    fn finish_suggestions(&mut self, generation: u64, result: Result<SuggestionSet, ServiceError>) {
        if generation != self.suggestions_generation {
            return;
        }
        // A new set clears an accept error raised against the old one.
        self.accept_error = None;
        self.suggestions = result.ok();
    }

    fn begin_accept(&mut self) -> Vec<ProtonDbEffect> {
        if self.accept_pending {
            return Vec::new();
        }
        self.accept_pending = true;
        self.accept_error = None;
        vec![ProtonDbEffect::Accept {
            session: self.session,
        }]
    }

    fn request_apply(
        &mut self,
        group: RecommendationGroup,
        group_key: String,
        current: &EnvVarRecord,
    ) -> Vec<ProtonDbEffect> {
        // One apply at a time, and none while a confirmation is open: an
        // apply's completion only closes what it opened.
        if group.env_vars.is_empty()
            || self.applying_group.is_some()
            || self.pending_overwrite.is_some()
        {
            return Vec::new();
        }
        let merge = merge_env_group(current, &group, &[]);
        if merge.conflicts.is_empty() {
            self.applying_group = Some(group_key);
            return vec![ProtonDbEffect::Apply {
                group,
                overwrite: Vec::new(),
                session: self.session,
            }];
        }
        self.applying_group = None;
        self.status = None;
        self.pending_overwrite = Some(PendingOverwrite {
            group,
            group_key,
            resolutions: merge
                .conflicts
                .iter()
                .map(|conflict| (conflict.key.clone(), OverwriteResolution::KeepCurrent))
                .collect(),
            conflicts: merge.conflicts,
        });
        Vec::new()
    }

    fn set_resolution(&mut self, key: &str, resolution: OverwriteResolution) {
        if let Some(pending) = self.pending_overwrite.as_mut() {
            if pending.resolutions.contains_key(key) {
                pending.resolutions.insert(key.to_owned(), resolution);
            }
        }
    }

    fn confirm_overwrite(&mut self) -> Vec<ProtonDbEffect> {
        let Some(pending) = self.pending_overwrite.take() else {
            return Vec::new();
        };
        let overwrite = pending.overwrite_keys();
        self.applying_group = Some(pending.group_key);
        vec![ProtonDbEffect::Apply {
            group: pending.group,
            overwrite,
            session: self.session,
        }]
    }

    fn applied(&mut self, message: String) -> Vec<ProtonDbEffect> {
        self.applying_group = None;
        self.pending_overwrite = None;
        self.status = Some(message);
        self.status_token += 1;
        vec![ProtonDbEffect::HoldStatus {
            token: self.status_token,
        }]
    }

    fn copied(&mut self, key: String, ok: bool) -> Vec<ProtonDbEffect> {
        self.copy_token += 1;
        let label = if ok {
            CopyLabel::Copied
        } else {
            CopyLabel::Failed
        };
        self.copy_labels
            .insert(key.clone(), (label, self.copy_token));
        vec![ProtonDbEffect::HoldCopyLabel {
            key,
            token: self.copy_token,
        }]
    }
}

impl crate::ViewModel for ProtonDbGuidance {
    type Intent = ProtonDbIntent;
    type Effect = ProtonDbEffect;

    fn reduce(&mut self, intent: ProtonDbIntent) -> Vec<ProtonDbEffect> {
        match intent {
            ProtonDbIntent::Show { profile, app_id } => self.show(profile, &app_id),
            ProtonDbIntent::Refresh => {
                // The suggestions in flight read the old cache: they are
                // outdated, and reload once the forced lookup lands.
                let mut effects = self.begin_lookup(true);
                if !effects.is_empty() {
                    effects.extend(self.begin_suggestions());
                }
                effects
            }
            ProtonDbIntent::LookupFinished { generation, result } => {
                self.finish_lookup(generation, result)
            }
            ProtonDbIntent::ReloadSuggestions => self.begin_suggestions(),
            ProtonDbIntent::SuggestionsFinished { generation, result } => {
                self.finish_suggestions(generation, result);
                Vec::new()
            }
            ProtonDbIntent::Dismiss { key } => {
                if let Some(set) = self.suggestions.as_mut() {
                    set.remove(&key);
                }
                Vec::new()
            }
            ProtonDbIntent::BeginAccept => self.begin_accept(),
            ProtonDbIntent::AcceptFinished { session, result } => {
                if session == self.session {
                    self.accept_pending = false;
                    self.accept_error = result.err();
                }
                Vec::new()
            }
            ProtonDbIntent::RequestApply {
                group,
                group_key,
                current,
            } => self.request_apply(group, group_key, &current),
            ProtonDbIntent::SetResolution { key, resolution } => {
                self.set_resolution(&key, resolution);
                Vec::new()
            }
            ProtonDbIntent::ConfirmOverwrite => self.confirm_overwrite(),
            ProtonDbIntent::CancelOverwrite => {
                self.pending_overwrite = None;
                Vec::new()
            }
            ProtonDbIntent::Applied { session, message } => {
                if session != self.session {
                    return Vec::new();
                }
                self.applied(message)
            }
            ProtonDbIntent::ClearStatus { token } => {
                if token == self.status_token {
                    self.status = None;
                }
                Vec::new()
            }
            ProtonDbIntent::Copied { key, ok } => self.copied(key, ok),
            ProtonDbIntent::ResetCopyLabel { key, token } => {
                if self
                    .copy_labels
                    .get(&key)
                    .is_some_and(|(_, current)| *current == token)
                {
                    self.copy_labels.remove(&key);
                }
                Vec::new()
            }
        }
    }
}
