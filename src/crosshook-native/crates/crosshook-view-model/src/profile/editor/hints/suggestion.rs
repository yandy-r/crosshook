//! Community runtime suggestion (`useProfilesPageProton.ts` and
//! `HeroProfileEditorSuggestionBanner`): a community profile for the same
//! game name requires a Proton version the user does not have.
//!
//! - **Query.** A saved profile (Classic `selectedProfile`) with a nonblank
//!   trimmed game name and the raw Steam path inputs. Matching the
//!   name to a community profile and comparing its Proton version with the
//!   installed runtimes is the bridge's work
//!   ([`EditorEffect::LoadProtonSuggestion`]).
//! - **No call per keystroke.** The suggestion is requested on load, when
//!   the context loads and when the game name or the Steam prefix path is
//!   committed (blur, pick, auto-populate). Editing either resets the
//!   suggestion, its dismissal and its error at once, with no service call;
//!   the same query is not asked twice.
//! - **Banner** ([`ProfileEditor::runtime_suggestion_banner`]). Only a
//!   `Missing` suggestion that was not dismissed shows `Runtime
//!   suggestion` with `Install recommended` (disabled while installing,
//!   without a recommended version or without a Steam root) and `Dismiss`.
//! - **Install** ([`EditorEffect::InstallProtonVersion`]). An error stays
//!   with the suggestion and shows in the banner while the banner is
//!   visible; a success dismisses it and forces the Proton install list to
//!   reload. The dismissed state never changes on an answer, so a banner
//!   dismissed during the install stays hidden, and silent, if it fails
//!   (Classic's `Missing && !suggestionDismissed`). An install keeps running
//!   across a reset: its answer then only reloads the install list, so it
//!   never dismisses a newer suggestion.

use std::fmt::Debug;

use super::super::intents::{EditorEffect, EditorSignal, RequestId};
use super::super::reduce::ProfileEditor;
use super::super::state::SteamClientPathInput;
use crate::error::{ServiceError, ServiceErrorKind};

/// Banner title.
pub const RUNTIME_SUGGESTION_TITLE: &str = "Runtime suggestion";
/// Install button while idle.
pub const RUNTIME_SUGGESTION_INSTALL: &str = "Install recommended";
/// Install button while the install runs.
pub const RUNTIME_SUGGESTION_INSTALLING: &str = "Installing\u{2026}";
/// Dismiss button.
pub const RUNTIME_SUGGESTION_DISMISS: &str = "Dismiss";

/// How the community's Proton version relates to the installed runtimes
/// (core `ProtonUpMatchStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ProtonMatchStatus {
    /// An install matches the community version.
    Matched,
    /// No install matches; `recommended_version` names one to install.
    Missing,
    /// The installs could not be read.
    #[default]
    Unknown,
}

/// The community suggestion for one game (core `ProtonUpSuggestion`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProtonSuggestion {
    /// Match status.
    pub status: ProtonMatchStatus,
    /// Proton version the community profile requires.
    pub community_version: Option<String>,
    /// Install that matches, when one does.
    pub matched_install_name: Option<String>,
    /// Version to install, when the community one is missing.
    pub recommended_version: Option<String>,
}

impl ProtonSuggestion {
    /// The version the banner names: Classic
    /// `community_version ?? recommended_version ?? ''`, blank ones aside.
    pub fn shown_version(&self) -> &str {
        self.community_version
            .as_deref()
            .and_then(Self::nonblank)
            .or_else(|| self.recommended_version.as_deref().and_then(Self::nonblank))
            .unwrap_or("")
    }

    /// The trimmed recommended version, when nonblank.
    pub fn installable_version(&self) -> Option<&str> {
        self.recommended_version.as_deref().and_then(Self::nonblank)
    }

    fn nonblank(version: &str) -> Option<&str> {
        Some(version.trim()).filter(|version| !version.is_empty())
    }
}

/// The banner text for `community_version` (Classic `HeroProfileEditorSuggestionBanner`).
pub fn runtime_suggestion_body(community_version: &str) -> String {
    if community_version.is_empty() {
        "This community profile recommends which is not currently installed. You can still launch with your current runtime."
            .to_owned()
    } else {
        format!(
            "This community profile recommends {community_version}, which is not currently installed. You can still launch with your current runtime."
        )
    }
}

/// What the runtime suggestion banner shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeSuggestionBanner<'a> {
    /// The community Proton version the body names (blank when unknown).
    pub community_version: &'a str,
    /// Body text.
    pub body: String,
    /// Install button label: `Install recommended` or `Installing…`.
    pub install_label: &'static str,
    /// Whether Install can start.
    pub can_install: bool,
    /// Why Install is unavailable when there is a version to install.
    pub install_disabled_reason: Option<&'static str>,
    /// The last install error, when one failed.
    pub error: Option<&'a str>,
}

/// What the suggestion was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SuggestionQuery {
    /// The saved profile's name.
    pub profile: String,
    /// Trimmed game name.
    pub game_name: String,
    /// Raw Steam path inputs resolved by the backend.
    pub steam_client_path: SteamClientPathInput,
}

/// Runtime state of the community runtime suggestion.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(in crate::profile::editor) struct SuggestionState {
    /// The query the suggestion was last requested for or answered under.
    pub(super) query: Option<SuggestionQuery>,
    /// The lookup in flight.
    pub(super) request: Option<RequestId>,
    /// The last answer for `query`.
    pub(super) suggestion: Option<ProtonSuggestion>,
    /// Dismiss was pressed for `query`.
    pub(super) dismissed: bool,
    /// The last install error for `query`.
    pub(super) error: Option<String>,
    /// The install in flight and the query it was started for.
    pub(super) install: Option<(RequestId, SuggestionQuery)>,
}

impl SuggestionState {
    /// Forgets the suggestion, its dismissal and its error. An install in
    /// flight keeps running.
    pub(in crate::profile::editor) fn reset(&mut self) {
        self.query = None;
        self.request = None;
        self.suggestion = None;
        self.dismissed = false;
        self.error = None;
    }
}

impl<B: Clone + Debug + PartialEq> ProfileEditor<B> {
    /// The suggestion answered for the draft's current query, when there is
    /// one.
    pub fn proton_suggestion(&self) -> Option<&ProtonSuggestion> {
        (self.suggestion.query == self.suggestion_query())
            .then_some(self.suggestion.suggestion.as_ref())
            .flatten()
    }

    /// Whether an install started from the banner is running.
    pub fn is_installing_suggested_proton(&self) -> bool {
        self.suggestion.install.is_some()
    }

    /// The banner, only for a `Missing` suggestion that was not dismissed.
    pub fn runtime_suggestion_banner(&self) -> Option<RuntimeSuggestionBanner<'_>> {
        let suggestion = self.proton_suggestion()?;
        if suggestion.status != ProtonMatchStatus::Missing || self.suggestion.dismissed {
            return None;
        }
        let installing = self.is_installing_suggested_proton();
        let community_version = suggestion.shown_version();
        let has_version = suggestion.installable_version().is_some();
        let has_writable_root = self
            .context
            .as_ref()
            .is_some_and(|context| context.has_writable_proton_install_root);
        Some(RuntimeSuggestionBanner {
            community_version,
            body: runtime_suggestion_body(community_version),
            install_label: if installing {
                RUNTIME_SUGGESTION_INSTALLING
            } else {
                RUNTIME_SUGGESTION_INSTALL
            },
            can_install: !installing && has_version && has_writable_root,
            install_disabled_reason: (!installing && has_version && !has_writable_root)
                .then_some("No writable trusted Proton install location is available."),
            error: self.suggestion.error.as_deref(),
        })
    }

    /// The query the draft would ask, when it has one.
    fn suggestion_query(&self) -> Option<SuggestionQuery> {
        let profile = self.saved_name()?;
        let game_name = self.draft().identity.game_name.trim();
        (!game_name.is_empty()).then(|| SuggestionQuery {
            profile: profile.to_owned(),
            game_name: game_name.to_owned(),
            steam_client_path: self.steam_client_path_input(),
        })
    }

    /// Asks the suggestion for the draft's query unless that query was
    /// already asked; with nothing to ask the previous suggestion is
    /// forgotten.
    pub(in crate::profile::editor) fn sync_proton_suggestion(&mut self) -> Vec<EditorEffect<B>> {
        let Some(query) = self.suggestion_query() else {
            self.suggestion.reset();
            return Vec::new();
        };
        if self.suggestion.query.as_ref() == Some(&query) {
            return Vec::new();
        }
        self.suggestion.reset();
        self.suggestion.query = Some(query.clone());
        let request = self.request_id();
        self.suggestion.request = Some(request);
        vec![EditorEffect::LoadProtonSuggestion {
            request,
            game_name: query.game_name,
            steam_client_path: query.steam_client_path,
        }]
    }

    /// The game name or the Steam root changed: when the query changed, the
    /// suggestion, its dismissal and its error are forgotten without a
    /// service call; the next commit asks again.
    pub(in crate::profile::editor) fn proton_suggestion_edited(&mut self) {
        if self
            .suggestion
            .query
            .as_ref()
            .is_some_and(|query| Some(query) != self.suggestion_query().as_ref())
        {
            self.suggestion.reset();
        }
    }

    /// Records the answer to [`EditorEffect::LoadProtonSuggestion`]; a stale
    /// one changes nothing. A failed lookup shows no suggestion (and is
    /// asked again on the next trigger when it was cancelled).
    pub(in crate::profile::editor) fn proton_suggestion_loaded(
        &mut self,
        request: RequestId,
        result: Result<ProtonSuggestion, ServiceError>,
    ) {
        if self.suggestion.request != Some(request) {
            return;
        }
        self.suggestion.request = None;
        match result {
            Ok(suggestion) => self.suggestion.suggestion = Some(suggestion),
            Err(error) => {
                self.suggestion.suggestion = None;
                if error.kind == ServiceErrorKind::Cancelled {
                    self.suggestion.query = None;
                }
            }
        }
    }

    /// Dismiss was pressed (the banner hides until the query changes).
    pub(in crate::profile::editor) fn dismiss_suggestion(&mut self) {
        self.suggestion.dismissed = true;
    }

    /// Install recommended was pressed: installs the banner's recommended
    /// version when the button is enabled.
    pub(in crate::profile::editor) fn install_suggested_proton(&mut self) -> Vec<EditorEffect<B>> {
        let Some(banner) = self.runtime_suggestion_banner() else {
            return Vec::new();
        };
        if !banner.can_install {
            return Vec::new();
        }
        let (Some(query), Some(version)) = (
            self.suggestion.query.clone(),
            self.suggestion
                .suggestion
                .as_ref()
                .and_then(ProtonSuggestion::installable_version)
                .map(str::to_owned),
        ) else {
            return Vec::new();
        };
        let request = self.request_id();
        self.suggestion.install = Some((request, query));
        self.suggestion.error = None;
        vec![EditorEffect::InstallProtonVersion { request, version }]
    }
    /// Records the answer to [`EditorEffect::InstallProtonVersion`]; a stale
    /// one changes nothing. A success reloads the Proton install list and,
    /// for the query it was started under, dismisses the banner; a failure
    /// keeps its error with the suggestion, again only for that query. The
    /// error shows and is spoken only while the banner is visible: one
    /// dismissed during the install stays hidden and silent, as in Classic.
    pub(in crate::profile::editor) fn proton_version_installed(
        &mut self,
        request: RequestId,
        result: Result<(), ServiceError>,
    ) -> Vec<EditorEffect<B>> {
        let Some((install, query)) = self.suggestion.install.clone() else {
            return Vec::new();
        };
        if install != request {
            return Vec::new();
        }
        self.suggestion.install = None;
        let same_query = self.suggestion.query.as_ref() == Some(&query);
        match result {
            Ok(()) => {
                let effects = self.request_proton_installs(true);
                if same_query {
                    self.suggestion.dismissed = true;
                }
                effects
            }
            Err(error) if error.kind == ServiceErrorKind::Cancelled => Vec::new(),
            Err(error) if same_query => {
                // The dismissed state is kept: the banner's visibility does
                // not change, so neither does the error's.
                self.suggestion.error = Some(error.message.clone());
                if !self.suggestion.dismissed {
                    self.signal(EditorSignal::Announce {
                        message: error.message,
                        assertive: true,
                    });
                }
                Vec::new()
            }
            Err(_) => Vec::new(),
        }
    }
}
