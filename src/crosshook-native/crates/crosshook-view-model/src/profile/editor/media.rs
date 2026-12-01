//! Media runtime state and handlers of [`ProfileEditor`]: art import and
//! art fetch, one in flight per slot, with fixed path-free notices.
//!
//! - **Import** opens the art chooser ([`EditorEffect::ImportArt`]). When it
//!   answers with a managed-media path, the path goes into the draft field
//!   through the same edit path as typing, so the form's dirty/save flow
//!   owns persistence; there is no second save path. A dismissed chooser
//!   changes nothing.
//! - **Fetch** asks the service for the art of the profile's art app id
//!   ([`EditorEffect::FetchArt`]). The service is cache first, so fetch is
//!   allowed offline and without an API key; those results say so. A fetched
//!   path is runtime art for the caches and never edits the draft.
//! - **One operation per slot, and the field is locked meanwhile**
//!   ([`ProfileEditor::is_editable`]): a second import or fetch on the same
//!   slot is ignored, and no manual edit can slip in between, so a
//!   completion never overwrites an edit made after it started. Clear is
//!   `SetText` with an empty value and follows the same rule.
//! - **Stale answers** are dropped by [`RequestId`], and opening another
//!   profile clears every slot, so answers for the previous profile are
//!   dropped as well.
//! - **Notices** are fixed, path-free texts ([`ArtNotice`]); an error shows
//!   the sanitized `ServiceError` message the bridge supplies.

use std::fmt::Debug;

use super::fields::ProfileField;
use super::intents::{EditorEffect, EditorSignal, RequestId};
use super::reduce::{LoadState, ProfileEditor, PICKER_FALLBACK};
use super::sections::ArtKind;
use super::validation::is_valid_art_app_id;
use crate::error::{ServiceError, ServiceErrorKind};

/// Fetch pressed without a usable art app id.
pub const ART_NEEDS_APP_ID: &str = "Add a Steam App ID before fetching art.";
/// Hint while no SteamGridDB API key is configured.
pub const ART_API_KEY_HINT: &str =
    "Add a SteamGridDB API key in Settings → SteamGridDB to fetch art online.";

/// Which media operation a slot is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtAction {
    /// The art chooser is open, then the pick is imported.
    Import,
    /// Art for the profile's app id is being looked up.
    Fetch,
}

impl ArtAction {
    /// Progress label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Import => "Importing\u{2026}",
            Self::Fetch => "Fetching\u{2026}",
        }
    }
}

/// A slot's last media outcome. Fixed text: never a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtNotice {
    /// Something went as expected (polite).
    Info(String),
    /// Something failed (assertive).
    Error(String),
}

impl ArtNotice {
    /// The text to show.
    pub fn text(&self) -> &str {
        match self {
            Self::Info(text) | Self::Error(text) => text,
        }
    }

    /// Whether this is an error (assertive).
    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }
}

/// Runtime media state of the three art slots; never persisted.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct MediaSlots([SlotMedia; ArtKind::ALL.len()]);

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct SlotMedia {
    /// The operation in flight and the request its answer carries.
    in_flight: Option<(ArtAction, RequestId)>,
    /// The last outcome.
    notice: Option<ArtNotice>,
}

impl MediaSlots {
    fn slot(&self, kind: ArtKind) -> &SlotMedia {
        // `ArtKind` is field-less and declared in `ALL` order.
        &self.0[kind as usize]
    }

    fn slot_mut(&mut self, kind: ArtKind) -> &mut SlotMedia {
        &mut self.0[kind as usize]
    }

    /// Forgets every slot's request and notice.
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    /// The operation in flight for `kind`, if any.
    pub(super) fn action(&self, kind: ArtKind) -> Option<ArtAction> {
        self.slot(kind).in_flight.map(|(action, _)| action)
    }

    /// The last outcome of `kind`, if any.
    pub(super) fn notice(&self, kind: ArtKind) -> Option<&ArtNotice> {
        self.slot(kind).notice.as_ref()
    }

    /// Starts `action` for `kind` and drops its previous notice.
    fn start(&mut self, kind: ArtKind, action: ArtAction, request: RequestId) {
        let slot = self.slot_mut(kind);
        slot.in_flight = Some((action, request));
        slot.notice = None;
    }

    /// Ends the `action` in flight for `kind` when `request` is its answer;
    /// a stale answer leaves the slot untouched. Returns whether it matched.
    fn finish(&mut self, kind: ArtKind, action: ArtAction, request: RequestId) -> bool {
        if self.slot(kind).in_flight != Some((action, request)) {
            return false;
        }
        self.slot_mut(kind).in_flight = None;
        true
    }

    /// An edit to `field` makes its slot's notice stale.
    pub(super) fn edited(&mut self, field: ProfileField) {
        if let Some(kind) = field.art_kind() {
            self.slot_mut(kind).notice = None;
        }
    }
}

fn imported(kind: ArtKind) -> String {
    format!(
        "{} art imported. Save the profile to keep it.",
        kind.label()
    )
}

fn fetched(kind: ArtKind) -> String {
    format!("{} art fetched.", kind.label())
}

fn fetched_offline(kind: ArtKind) -> String {
    format!("Offline: {} art loaded from the local cache.", kind.label())
}

fn fetched_keyless(kind: ArtKind) -> String {
    format!(
        "No SteamGridDB API key: {} art loaded from the local cache.",
        kind.label()
    )
}

fn no_art(kind: ArtKind) -> String {
    format!("No {} art was found for this Steam App ID.", kind.label())
}

fn no_art_offline(kind: ArtKind) -> String {
    format!(
        "Offline: no cached {} art. Connect, or import an image.",
        kind.label()
    )
}

fn no_art_keyless(kind: ArtKind) -> String {
    format!(
        "No SteamGridDB API key and no cached {} art. Add one in Settings, or import an image.",
        kind.label()
    )
}

impl<B: Clone + Debug + PartialEq> ProfileEditor<B> {
    /// The art slot of `field` when a media operation can start on it: a
    /// profile is open and ready and the slot is idle.
    pub(super) fn art_slot_ready(&self, field: ProfileField) -> Option<ArtKind> {
        let kind = field.art_kind()?;
        (self.opened.is_some()
            && self.load == LoadState::Ready
            && self.media.action(kind).is_none())
        .then_some(kind)
    }

    pub(super) fn import_art(&mut self, field: ProfileField) -> Vec<EditorEffect<B>> {
        let Some(kind) = self.art_slot_ready(field) else {
            return Vec::new();
        };
        let request = self.request_id();
        self.media.start(kind, ArtAction::Import, request);
        vec![EditorEffect::ImportArt {
            request,
            field,
            spec: kind.picker(),
        }]
    }

    pub(super) fn fetch_art(&mut self, field: ProfileField) -> Vec<EditorEffect<B>> {
        let Some(kind) = self.art_slot_ready(field) else {
            return Vec::new();
        };
        let app_id = self.draft().runtime.art_app_id().to_owned();
        if !is_valid_art_app_id(&app_id) {
            // Nothing to look up: say so instead of staying silent.
            self.show_notice(kind, ArtNotice::Error(ART_NEEDS_APP_ID.to_owned()));
            return Vec::new();
        }
        let request = self.request_id();
        self.media.start(kind, ArtAction::Fetch, request);
        vec![EditorEffect::FetchArt {
            request,
            field,
            app_id,
        }]
    }

    pub(super) fn art_imported(
        &mut self,
        request: RequestId,
        field: ProfileField,
        result: Result<Option<String>, ServiceError>,
    ) -> Vec<EditorEffect<B>> {
        let Some(kind) = field.art_kind() else {
            return Vec::new();
        };
        if !self.media.finish(kind, ArtAction::Import, request) {
            return Vec::new();
        }
        match result {
            // The slot is unlocked again, so the edit path accepts the path.
            Ok(Some(path)) if !path.trim().is_empty() => {
                self.set_text(field, path);
                self.signal(EditorSignal::ArtChanged);
                self.show_notice(kind, ArtNotice::Info(imported(kind)));
            }
            // Chooser dismissed.
            Ok(_) => {}
            Err(error) if error.kind == ServiceErrorKind::Cancelled => {}
            Err(error) => self.show_notice(
                kind,
                ArtNotice::Error(format!("{} {PICKER_FALLBACK}", error.message)),
            ),
        }
        Vec::new()
    }

    pub(super) fn art_fetched(
        &mut self,
        request: RequestId,
        field: ProfileField,
        result: Result<Option<String>, ServiceError>,
    ) -> Vec<EditorEffect<B>> {
        let Some(kind) = field.art_kind() else {
            return Vec::new();
        };
        if !self.media.finish(kind, ArtAction::Fetch, request) {
            return Vec::new();
        }
        // Fetched art is runtime art for the caches: the draft is never edited.
        let (offline, keyless) = match &self.context {
            Some(context) => (context.offline_mode, !context.has_steamgriddb_api_key),
            None => (false, false),
        };
        match result {
            Ok(Some(path)) if !path.is_empty() => {
                self.signal(EditorSignal::ArtChanged);
                let note = if offline {
                    fetched_offline(kind)
                } else if keyless {
                    fetched_keyless(kind)
                } else {
                    fetched(kind)
                };
                self.show_notice(kind, ArtNotice::Info(note));
            }
            Ok(_) => {
                let note = if offline {
                    no_art_offline(kind)
                } else if keyless {
                    no_art_keyless(kind)
                } else {
                    no_art(kind)
                };
                self.show_notice(kind, ArtNotice::Info(note));
            }
            Err(error) if error.kind == ServiceErrorKind::Cancelled => {}
            Err(error) => self.show_notice(kind, ArtNotice::Error(error.message)),
        }
        Vec::new()
    }

    /// Stores `notice` on `kind` and speaks it (errors assertively).
    fn show_notice(&mut self, kind: ArtKind, notice: ArtNotice) {
        let assertive = notice.is_error();
        let message = notice.text().to_owned();
        self.media.slot_mut(kind).notice = Some(notice);
        self.signal(EditorSignal::Announce { message, assertive });
    }
}
