//! Steam auto-populate (`AutoPopulate.tsx`): one scan of the game and Steam
//! install proposing an App ID, a prefix path and a Proton path, each
//! applied on demand.

use crate::error::ServiceError;

/// Discovery outcome of one auto-populated value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscoveryState {
    /// Nothing found.
    NotFound,
    /// One value found.
    Found,
    /// Several candidates; nothing proposed with confidence.
    Ambiguous,
}

/// One proposed value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovery {
    /// Outcome.
    pub state: DiscoveryState,
    /// Proposed value (may be empty).
    pub value: String,
}

/// Result of one auto-populate scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoPopulateResult {
    /// Steam App ID proposal.
    pub app_id: Discovery,
    /// Prefix (compatdata) path proposal.
    pub compatdata_path: Discovery,
    /// Proton path proposal.
    pub proton_path: Discovery,
    /// Discovery steps, in order.
    pub diagnostics: Vec<String>,
    /// Hints for manual entry.
    pub manual_hints: Vec<String>,
}

/// The value an auto-populate card proposes for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AutoPopulateTarget {
    /// `steam.app_id`.
    AppId,
    /// `steam.compatdata_path`.
    CompatdataPath,
    /// `steam.proton_path`.
    ProtonPath,
}

impl AutoPopulateTarget {
    /// Every card, in display order.
    pub const ALL: &'static [Self] = &[Self::AppId, Self::CompatdataPath, Self::ProtonPath];

    /// Card label.
    pub fn label(self) -> &'static str {
        match self {
            Self::AppId => "Steam App ID",
            Self::CompatdataPath => "Prefix Path",
            Self::ProtonPath => "Proton Path",
        }
    }
}

/// What a card shows as its state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardState {
    /// Not scanned and the field is empty.
    Idle,
    /// Not scanned and the field has a value.
    Saved,
    /// A scan result.
    Discovered(DiscoveryState),
}

impl CardState {
    /// Badge text.
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Not Scanned",
            Self::Saved => "Saved",
            Self::Discovered(DiscoveryState::Found) => "Found",
            Self::Discovered(DiscoveryState::Ambiguous) => "Ambiguous",
            Self::Discovered(DiscoveryState::NotFound) => "Not Found",
        }
    }
}

/// One card of the auto-populate panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoPopulateCard {
    /// Which value.
    pub target: AutoPopulateTarget,
    /// Badge state.
    pub state: CardState,
    /// The field's current value (`unset` is the view's job).
    pub current: String,
    /// Proposed value, empty when none.
    pub proposed: String,
    /// Whether Apply is offered: found, non-empty and different (trimmed)
    /// from the current value.
    pub can_apply: bool,
}

/// Auto-populate panel state.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum AutoPopulateState {
    /// No scan yet (or the profile changed).
    #[default]
    Idle,
    /// A scan is running.
    Scanning,
    /// The last scan finished.
    Done(AutoPopulateResult),
    /// The last scan failed (sanitized message).
    Failed(String),
}

impl AutoPopulateState {
    /// The last result, if any.
    pub fn result(&self) -> Option<&AutoPopulateResult> {
        match self {
            Self::Done(result) => Some(result),
            _ => None,
        }
    }

    /// The card for `target` given the field's `current` value.
    pub fn card(&self, target: AutoPopulateTarget, current: &str) -> AutoPopulateCard {
        let discovery = self.result().map(|result| match target {
            AutoPopulateTarget::AppId => &result.app_id,
            AutoPopulateTarget::CompatdataPath => &result.compatdata_path,
            AutoPopulateTarget::ProtonPath => &result.proton_path,
        });
        let state = match discovery {
            Some(found) => CardState::Discovered(found.state),
            None if current.trim().is_empty() => CardState::Idle,
            None => CardState::Saved,
        };
        let proposed = discovery.map(|d| d.value.clone()).unwrap_or_default();
        let can_apply = matches!(state, CardState::Discovered(DiscoveryState::Found))
            && !proposed.trim().is_empty()
            && proposed.trim() != current.trim();
        AutoPopulateCard {
            target,
            state,
            current: current.to_owned(),
            proposed,
            can_apply,
        }
    }

    /// Records a scan result.
    pub(super) fn finish(&mut self, result: Result<AutoPopulateResult, ServiceError>) {
        *self = match result {
            Ok(result) => Self::Done(result),
            Err(error) => Self::Failed(error.message),
        };
    }
}
