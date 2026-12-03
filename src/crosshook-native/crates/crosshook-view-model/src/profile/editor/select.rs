//! Read-only selectors the view calls every frame. All are cheap: lists
//! are sorted and labelled once when they load.

use std::fmt::Debug;

use super::autopopulate::{AutoPopulateCard, AutoPopulateState, AutoPopulateTarget};
use super::fields::{EditorSection, ProfileField};
use super::media::{ArtAction, ArtNotice, ART_API_KEY_HINT};
use super::reduce::{LoadState, ProfileEditor, ProtonInstalls};
use super::sections::{art_source, ArtSource, UmuPreference};
use super::state::{ProfileDraft, ProtonInstallOption};
use super::validation::{self, inline_error, is_valid_art_app_id};
use crate::form::{Form, FormError, FormModel, SubmitState};

/// Notice shown while the trainer gamescope config is generated from the
/// game's.
pub const TRAINER_GAMESCOPE_DERIVED: &str = "Trainer gamescope is auto-generated from the game config. Edit any value here and save the profile to create a trainer-specific override.";
/// The trainer gamescope panel's hint under its enable checkbox (Classic
/// `enableHint`).
pub const TRAINER_GAMESCOPE_ENABLE_HINT: &str = "Required when the game also launches under gamescope. The trainer runs in its own compositor window so it can display alongside the game.";
/// Network isolation tooltip when the trainer allows it.
pub const NETWORK_ISOLATION_HELP: &str = "Isolates the trainer in a network namespace via unshare --net, blocking outbound connections like telemetry and update checks. This function may not work on all platforms.";

/// How the network isolation checkbox shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkIsolationView {
    /// Checked state (forced off when the trainer needs the network).
    pub checked: bool,
    /// Whether the checkbox is disabled.
    pub disabled: bool,
    /// Tooltip / help text.
    pub help: String,
}

impl<B: Clone + Debug + PartialEq> ProfileEditor<B> {
    /// The form (dirty, touched and error state).
    pub fn form(&self) -> &Form<ProfileDraft> {
        &self.form
    }

    /// Load state of the opened profile.
    pub fn load_state(&self) -> &LoadState {
        &self.load
    }

    /// Selected section.
    pub fn section(&self) -> EditorSection {
        self.section
    }

    /// Sections the current method shows, in order.
    pub fn sections(&self) -> Vec<EditorSection> {
        EditorSection::ALL
            .iter()
            .copied()
            .filter(|section| section.available(self.method()))
            .collect()
    }

    /// Fields of `section` shown for the current method.
    pub fn fields(&self, section: EditorSection) -> &'static [ProfileField] {
        section.fields(self.method())
    }

    /// Error to show next to `field`: a save or backend error once the field
    /// is touched, else the inline (non-blocking) check, else a picker error.
    pub fn field_error(&self, field: ProfileField) -> Option<String> {
        if self.form.is_touched(field) {
            if let Some(message) = self.form.error(field) {
                return Some(message.to_owned());
            }
        }
        if let Some(message) = inline_error(self.draft(), field) {
            return Some(message.to_owned());
        }
        match &self.picker_notice {
            Some((notice_field, message)) if *notice_field == field => Some(message.clone()),
            _ => None,
        }
    }

    /// Errors on fields the current method hides (a backend error can name
    /// one), as `Label: message` lines for the banner.
    pub fn hidden_field_errors(&self) -> Vec<String> {
        ProfileDraft::FIELDS
            .iter()
            .filter(|field| !field.visible(self.method()))
            .filter_map(|&field| {
                self.form
                    .error(field)
                    .map(|message| format!("{}: {message}", field.label()))
            })
            .collect()
    }

    /// Form-level error (banner), if any.
    pub fn form_error(&self) -> Option<&FormError> {
        self.form.form_error()
    }

    /// Whether any field differs from the loaded profile.
    pub fn is_dirty(&self) -> bool {
        self.form.is_form_dirty()
    }

    /// Whether a save is in flight.
    pub fn is_saving(&self) -> bool {
        matches!(self.form.submit_state(), SubmitState::Submitting(_))
    }

    /// Whether Save is enabled: a profile is open and ready, nothing is in
    /// flight, and it is new or has edits.
    pub fn can_save(&self) -> bool {
        self.is_open()
            && self.load == LoadState::Ready
            && !self.is_saving()
            && (self.saved_name().is_none() || self.is_dirty())
    }

    /// Detected Proton installs.
    pub fn proton_installs(&self) -> &ProtonInstalls {
        &self.proton
    }

    /// Installs with labels, and the index matching the active method's
    /// Proton path (trimmed), if any.
    pub fn proton_options(&self) -> (&[ProtonInstallOption], &[String], Option<usize>) {
        let (installs, labels): (&[ProtonInstallOption], &[String]) = match &self.proton {
            ProtonInstalls::Loaded(i, l) | ProtonInstalls::Loading(i, l) => (i, l),
            _ => (&[], &[]),
        };
        let current = self
            .draft()
            .runtime
            .proton_field()
            .and_then(|field| self.draft().text(field))
            .unwrap_or_default()
            .trim();
        let selected = installs.iter().position(|i| i.path.trim() == current);
        (installs, labels, selected)
    }

    /// Proton discovery error, if the last discovery failed.
    pub fn proton_error(&self) -> Option<&str> {
        match &self.proton {
            ProtonInstalls::Failed(message) => Some(message),
            _ => None,
        }
    }

    /// The global umu default (Auto until the context loads).
    pub fn global_umu_preference(&self) -> UmuPreference {
        self.context
            .as_ref()
            .map_or(UmuPreference::Auto, |c| c.global_umu_preference)
    }

    /// Trainer catalog error text, Classic style, if the catalog failed.
    pub fn trainer_types_error(&self) -> Option<String> {
        let error = self.context.as_ref()?.trainer_types_error.as_ref()?;
        Some(format!(
            "{error} Showing \"Unknown\" only until the catalog loads."
        ))
    }

    /// Network isolation checkbox state.
    pub fn network_isolation(&self) -> NetworkIsolationView {
        let requires = self.trainer_requires_network();
        let help = if requires {
            let id = self.draft().trainer.trainer_type.trim();
            let name = self
                .trainer_types()
                .into_iter()
                .find(|entry| entry.id == id)
                .map_or_else(|| "This trainer type".to_owned(), |e| e.display_name);
            format!("Disabled \u{2014} {name} requires network access.")
        } else {
            NETWORK_ISOLATION_HELP.to_owned()
        };
        NetworkIsolationView {
            checked: !requires && self.draft().trainer.network_isolation,
            disabled: requires,
            help,
        }
    }

    /// The derived-config notice while the shown trainer gamescope config
    /// is generated from the game's (Classic shows it exactly then; an edit
    /// that leaves the trainer's own config on hides it).
    pub fn trainer_gamescope_notice(&self) -> Option<&'static str> {
        self.draft()
            .trainer
            .gamescope_from_game()
            .then_some(TRAINER_GAMESCOPE_DERIVED)
    }

    /// Prefix dependency input text.
    pub fn dependency_input(&self) -> &str {
        &self.dependency_input
    }

    /// Prefix dependency add error, if any.
    pub fn dependency_error(&self) -> Option<&str> {
        self.dependency_error.as_deref()
    }

    /// Existing profile names for the Profile Name suggestions (Classic's
    /// `datalist`): verbatim, in the context's order, empty until the
    /// context loads or when none exist. Typing never re-loads them; only
    /// `EditorIntent::RefreshContext` does.
    pub fn profile_name_suggestions(&self) -> &[String] {
        self.context
            .as_ref()
            .map_or(&[], |context| context.profile_names.as_slice())
    }

    /// The known prefix dependency verbs for the dependency input's
    /// suggestions (Classic's `datalist`), in Classic's order.
    pub fn prefix_dependency_suggestions(&self) -> &'static [&'static str] {
        validation::KNOWN_PREFIX_DEPENDENCIES
    }

    /// Auto-populate panel state.
    pub fn autopopulate(&self) -> &AutoPopulateState {
        &self.autopopulate
    }

    /// Whether Auto-Populate can run (a game path is set, no scan running).
    pub fn can_autopopulate(&self) -> bool {
        !self.draft().identity.executable_path.trim().is_empty()
            && self.autopopulate != AutoPopulateState::Scanning
    }

    /// One auto-populate card.
    pub fn autopopulate_card(&self, target: AutoPopulateTarget) -> AutoPopulateCard {
        let runtime = &self.draft().runtime;
        let current = match target {
            AutoPopulateTarget::AppId => &runtime.steam_app_id,
            AutoPopulateTarget::CompatdataPath => &runtime.steam_compatdata_path,
            AutoPopulateTarget::ProtonPath => &runtime.steam_proton_path,
        };
        self.autopopulate.card(target, current)
    }

    /// Art source of a media slot field.
    pub fn art_source(&self, field: ProfileField) -> ArtSource {
        let path = self.draft().text(field).unwrap_or_default();
        art_source(path, self.draft().runtime.art_app_id())
    }

    /// The Game section's "Cover art source" row: `Custom`, `Steam` or `None`.
    pub fn cover_art_source_label(&self) -> &'static str {
        match self.art_source(ProfileField::CoverArtPath) {
            ArtSource::Custom => "Custom",
            ArtSource::Auto => "Steam",
            ArtSource::NotSet => "None",
        }
    }

    /// The media operation in flight for the art slot `field`; `None` when
    /// the slot is idle or `field` is not an art field.
    pub fn art_action(&self, field: ProfileField) -> Option<ArtAction> {
        field.art_kind().and_then(|kind| self.media.action(kind))
    }

    /// Whether an import or fetch is in flight for the art slot `field`.
    /// [`Self::is_editable`] is `false` meanwhile, so a manual edit cannot
    /// slip in before the answer lands.
    pub fn art_busy(&self, field: ProfileField) -> bool {
        self.art_action(field).is_some()
    }

    /// The last media outcome of the art slot `field` (fixed, path-free
    /// text); `None` until one happened or after the field was edited.
    pub fn art_notice(&self, field: ProfileField) -> Option<&ArtNotice> {
        field.art_kind().and_then(|kind| self.media.notice(kind))
    }

    /// Whether Import can start on `field`: a profile is open and ready and
    /// the slot is idle.
    pub fn can_import_art(&self, field: ProfileField) -> bool {
        self.art_slot_ready(field).is_some()
    }

    /// Whether Fetch can start on `field`: as [`Self::can_import_art`], and
    /// the profile has a valid, nonzero art app id. Offline mode and a
    /// missing API key do not block it (the lookup is cache first).
    pub fn can_fetch_art(&self, field: ProfileField) -> bool {
        self.art_slot_ready(field).is_some()
            && is_valid_art_app_id(self.draft().runtime.art_app_id())
    }

    /// The Settings-directed hint while no SteamGridDB API key is configured
    /// and a profile is open; `None` otherwise (also until the context has
    /// loaded, while the key is unknown).
    pub fn art_api_key_hint(&self) -> Option<&'static str> {
        (self.is_open()
            && self
                .context
                .as_ref()
                .is_some_and(|context| !context.has_steamgriddb_api_key))
        .then_some(ART_API_KEY_HINT)
    }
}
