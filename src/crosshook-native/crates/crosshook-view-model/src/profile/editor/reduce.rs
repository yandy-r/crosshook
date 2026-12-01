//! [`ProfileEditor`]: the editor's state and its reducer.

use std::fmt::Debug;

use super::autopopulate::AutoPopulateState;
use super::fields::{EditorSection, ProfileField};
use super::intents::{
    EditorEffect, EditorIntent, EditorSignal, LoadedProfile, OpenTarget, RequestId,
};
use super::sections::identity::derived_working_directory;
use super::state::{EditorContext, ProfileDraft, ProtonInstallOption, TrainerTypeOption};
use super::validation::check_prefix_dependency;
use crate::error::{ServiceError, ServiceErrorKind};
use crate::form::Form;
use crate::launch::LaunchMethod;
use crate::ViewModel;

/// Polite confirmation after a successful save.
pub const SAVED_MESSAGE: &str = "Profile saved.";
/// Shown with a picker error: the typed-path fallback.
pub const PICKER_FALLBACK: &str = "Type the path instead.";

/// Where the opened profile is in its load cycle.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum LoadState {
    /// Nothing opened yet.
    #[default]
    Empty,
    /// A load is in flight (the previous profile, if any, stays shown).
    Loading,
    /// A profile is open.
    Ready,
    /// The last open failed (sanitized message).
    Failed(String),
}

/// Detected Proton installs as the select shows them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ProtonInstalls {
    /// Not requested yet.
    #[default]
    Idle,
    /// Discovery in flight (the previous list, if any, is kept).
    Loading(Vec<ProtonInstallOption>, Vec<String>),
    /// Sorted installs and their labels.
    Loaded(Vec<ProtonInstallOption>, Vec<String>),
    /// Discovery failed (sanitized message); the path stays editable.
    Failed(String),
}

#[derive(Debug, Clone)]
pub(super) struct Opened<B> {
    /// Saved name; `None` until a new profile's first save.
    pub(super) name: Option<String>,
    pub(super) base: B,
}

/// The profile editor view-model. See the module docs of
/// [`crate::profile::editor`].
#[derive(Debug, Clone)]
pub struct ProfileEditor<B> {
    pub(super) form: Form<ProfileDraft>,
    pub(super) opened: Option<Opened<B>>,
    pub(super) load: LoadState,
    pub(super) load_request: Option<RequestId>,
    /// Name of a post-save reload; skipped when edits happened meanwhile.
    pub(super) reload_after_save: Option<RequestId>,
    pub(super) section: EditorSection,
    pub(super) context: Option<EditorContext>,
    pub(super) context_requested: bool,
    pub(super) proton: ProtonInstalls,
    pub(super) proton_request: Option<RequestId>,
    /// Steam client root the current install list was detected under.
    pub(super) proton_root: Option<Option<String>>,
    pub(super) autopopulate: AutoPopulateState,
    pub(super) autopopulate_request: Option<RequestId>,
    pub(super) dependency_input: String,
    pub(super) dependency_error: Option<String>,
    pub(super) pick_request: Option<RequestId>,
    pub(super) picker_notice: Option<(ProfileField, String)>,
    pub(super) media: super::media::MediaSlots,
    /// An open requested while a save ran; issued once the save finishes.
    pub(super) pending_open: Option<OpenTarget>,
    pub(super) signals: Vec<EditorSignal>,
    pub(super) next_request: u64,
}

impl<B> Default for ProfileEditor<B> {
    fn default() -> Self {
        Self {
            form: Form::new(ProfileDraft::default()),
            opened: None,
            load: LoadState::Empty,
            load_request: None,
            reload_after_save: None,
            section: EditorSection::default(),
            context: None,
            context_requested: false,
            proton: ProtonInstalls::Idle,
            proton_request: None,
            proton_root: None,
            autopopulate: AutoPopulateState::Idle,
            autopopulate_request: None,
            dependency_input: String::new(),
            dependency_error: None,
            pick_request: None,
            picker_notice: None,
            media: super::media::MediaSlots::default(),
            pending_open: None,
            signals: Vec::new(),
            next_request: 0,
        }
    }
}

impl<B: Clone + Debug + PartialEq> ViewModel for ProfileEditor<B> {
    type Intent = EditorIntent<B>;
    type Effect = EditorEffect<B>;

    fn reduce(&mut self, intent: EditorIntent<B>) -> Vec<EditorEffect<B>> {
        use EditorIntent as I;
        match intent {
            I::Mount => self.mount(),
            I::Open(target) => self.open(target),
            I::Loaded { request, result } => self.loaded(request, result),
            I::ContextLoaded(result) => self.context_loaded(result),
            I::ProtonInstallsLoaded { request, result } => {
                self.proton_loaded(request, result);
                Vec::new()
            }
            I::ReloadProtonInstalls => self.request_proton_installs(true),
            I::SetText { field, value } => {
                self.set_text(field, value);
                Vec::new()
            }
            I::SetLaunchMethod(method) => self.edit(ProfileField::LaunchMethod, |d| {
                d.runtime.launch_method = method;
            }),
            I::SetUmuPreference(value) => self.edit(ProfileField::UmuPreference, |d| {
                d.runtime.umu_preference = value;
            }),
            I::SetTrainerType(id) => self.edit(ProfileField::TrainerType, |d| {
                d.trainer.trainer_type = id;
            }),
            I::SetLoadingMode(mode) => self.edit(ProfileField::TrainerLoadingMode, |d| {
                d.trainer.loading_mode = mode;
            }),
            I::SetNetworkIsolation(on) if !self.trainer_requires_network() => {
                self.edit(ProfileField::NetworkIsolation, |d| {
                    d.trainer.network_isolation = on;
                })
            }
            I::SetNetworkIsolation(_) => Vec::new(),
            I::SetTrainerGamescope(on) => self.edit(ProfileField::TrainerGamescope, |d| {
                d.trainer.gamescope_enabled = on;
            }),
            I::ChooseProtonInstall(path) => {
                if let Some(field) = self.draft().runtime.proton_field() {
                    if !path.trim().is_empty() {
                        self.set_text(field, path);
                    }
                }
                Vec::new()
            }
            I::DependencyInput(text) => {
                self.dependency_input = text;
                self.dependency_error = None;
                Vec::new()
            }
            I::AddDependency => self.add_dependency(),
            I::RemoveDependency(verb) => self.edit(ProfileField::PrefixDependencies, |d| {
                d.trainer
                    .required_protontricks
                    .retain(|entry| *entry != verb);
            }),
            I::Blur(field) => self.blur(field),
            I::SelectSection(section) => {
                if section.available(self.method()) {
                    self.section = section;
                }
                Vec::new()
            }
            I::Browse(field) => self.browse(field),
            I::PathPicked {
                request,
                field,
                result,
            } => self.path_picked(request, field, result),
            I::ImportArt(field) => self.import_art(field),
            I::FetchArt(field) => self.fetch_art(field),
            I::ArtImported {
                request,
                field,
                result,
            } => self.art_imported(request, field, result),
            I::ArtFetched {
                request,
                field,
                result,
            } => self.art_fetched(request, field, result),
            I::RunAutoPopulate => self.run_autopopulate(),
            I::AutoPopulated { request, result } => {
                if self.autopopulate_request == Some(request) {
                    self.autopopulate_request = None;
                    match result {
                        Err(error) if error.kind == ServiceErrorKind::Cancelled => {
                            self.autopopulate = AutoPopulateState::Idle;
                        }
                        result => self.autopopulate.finish(result),
                    }
                }
                Vec::new()
            }
            I::ApplyAutoPopulate(target) => self.apply_autopopulate(target),
            I::OpenSettings => {
                self.signal(EditorSignal::OpenSettings);
                Vec::new()
            }
            I::Save => self.save(),
            I::SaveFinished { id, result } => self.save_finished(id, result),
            I::Persisted {
                name,
                renamed_from,
                saved,
                loaded,
            } => {
                self.persisted(&name, renamed_from.as_deref(), &saved, *loaded);
                Vec::new()
            }
        }
    }
}

impl<B: Clone + Debug + PartialEq> ProfileEditor<B> {
    pub(super) fn request_id(&mut self) -> RequestId {
        self.next_request += 1;
        RequestId(self.next_request)
    }

    pub(super) fn signal(&mut self, signal: EditorSignal) {
        self.signals.push(signal);
    }

    /// Drains the focus and announcement requests raised since the last call.
    pub fn take_signals(&mut self) -> Vec<EditorSignal> {
        std::mem::take(&mut self.signals)
    }

    fn mount(&mut self) -> Vec<EditorEffect<B>> {
        if std::mem::replace(&mut self.context_requested, true) {
            return Vec::new();
        }
        vec![EditorEffect::LoadContext]
    }

    pub(super) fn open(&mut self, target: OpenTarget) -> Vec<EditorEffect<B>> {
        // Replacing the form mid-save would drop the save's result.
        if self.is_saving() {
            self.pending_open = Some(target);
            return Vec::new();
        }
        self.pending_open = None;
        let request = self.request_id();
        self.load_request = Some(request);
        self.reload_after_save = None;
        self.load = LoadState::Loading;
        self.media.clear();
        vec![match target {
            OpenTarget::Existing(name) => EditorEffect::LoadProfile { request, name },
            OpenTarget::New => EditorEffect::CreateProfile { request },
        }]
    }

    fn loaded(
        &mut self,
        request: RequestId,
        result: Result<Box<LoadedProfile<B>>, ServiceError>,
    ) -> Vec<EditorEffect<B>> {
        if self.load_request != Some(request) {
            return Vec::new();
        }
        self.load_request = None;
        let after_save = self.reload_after_save.take() == Some(request);
        match result {
            // A save's reload never replaces edits made while it ran
            // (Classic `keepDraftEditedSince`) nor a save started since. It
            // still adopts the saved profile as the base, so the next save
            // writes every field that differs from what is on disk.
            Ok(profile) if after_save && (self.form.is_form_dirty() || self.is_saving()) => {
                let profile = *profile;
                self.opened = Some(Opened {
                    name: profile.name,
                    base: profile.base,
                });
                self.load = LoadState::Ready;
                Vec::new()
            }
            Ok(profile) => {
                let profile = *profile;
                // Keep the shown section when a post-save reload refreshes.
                if !after_save {
                    self.section = EditorSection::Identity;
                    self.autopopulate = AutoPopulateState::Idle;
                    self.autopopulate_request = None;
                    self.dependency_input.clear();
                    self.dependency_error = None;
                    self.picker_notice = None;
                    self.pick_request = None;
                }
                self.form.reset(profile.draft);
                self.opened = Some(Opened {
                    name: profile.name,
                    base: profile.base,
                });
                self.load = LoadState::Ready;
                if !self.section.available(self.method()) {
                    self.section = EditorSection::Identity;
                }
                self.request_proton_installs(false)
            }
            Err(error) if error.kind == ServiceErrorKind::Cancelled => {
                self.load = self.ready_or_empty();
                Vec::new()
            }
            Err(error) if after_save => {
                // The save itself succeeded; keep showing what was saved.
                self.load = LoadState::Ready;
                self.form.show_error(&error);
                Vec::new()
            }
            Err(error) => {
                self.signal(EditorSignal::Announce {
                    message: error.message.clone(),
                    assertive: true,
                });
                self.load = LoadState::Failed(error.message);
                Vec::new()
            }
        }
    }

    fn ready_or_empty(&self) -> LoadState {
        if self.opened.is_some() {
            LoadState::Ready
        } else {
            LoadState::Empty
        }
    }

    fn context_loaded(
        &mut self,
        result: Result<EditorContext, ServiceError>,
    ) -> Vec<EditorEffect<B>> {
        let context = match result {
            Ok(context) => context,
            Err(error) if error.kind == ServiceErrorKind::Cancelled => {
                // Let the next mount retry.
                self.context_requested = false;
                return Vec::new();
            }
            Err(error) => EditorContext {
                default_steam_client_install_path: String::new(),
                trainer_types: Vec::new(),
                trainer_types_error: Some(error.message),
                global_umu_preference: super::sections::UmuPreference::Auto,
                offline_mode: false,
                has_steamgriddb_api_key: false,
            },
        };
        self.context = Some(context);
        self.request_proton_installs(false)
    }

    /// Applies an edit of `field` when a profile is open and the field is
    /// editable. Edits never emit effects (no service call per keystroke).
    fn edit(
        &mut self,
        field: ProfileField,
        apply: impl FnOnce(&mut ProfileDraft),
    ) -> Vec<EditorEffect<B>> {
        if self.opened.is_none() || !self.is_editable(field) {
            return Vec::new();
        }
        self.form.edit(field, apply);
        if field == ProfileField::LaunchMethod && !self.section.available(self.method()) {
            self.section = EditorSection::Runtime;
        }
        if self
            .picker_notice
            .as_ref()
            .is_some_and(|(f, _)| *f == field)
        {
            self.picker_notice = None;
        }
        self.media.edited(field);
        Vec::new()
    }

    pub(super) fn set_text(&mut self, field: ProfileField, value: String) {
        if !field.is_text() {
            debug_assert!(false, "SetText on non-text field {field:?}");
            return;
        }
        if field == ProfileField::ExecutablePath {
            let current = self.draft().runtime.working_directory.clone();
            let previous = self.draft().identity.executable_path.clone();
            let working = derived_working_directory(&previous, &value, &current);
            self.edit(field, |d| {
                d.identity.executable_path = value;
                d.runtime.working_directory = working;
            });
            return;
        }
        self.edit(field, |d| {
            if let Some(text) = d.text_mut(field) {
                *text = value;
            }
        });
    }

    fn blur(&mut self, field: ProfileField) -> Vec<EditorEffect<B>> {
        self.form.touch(field);
        // The derived Steam root may change with the prefix path; refetch
        // on blur, never per keystroke.
        if field == ProfileField::SteamCompatdataPath {
            return self.request_proton_installs(false);
        }
        Vec::new()
    }

    fn add_dependency(&mut self) -> Vec<EditorEffect<B>> {
        if self.opened.is_none() || !self.is_editable(ProfileField::PrefixDependencies) {
            return Vec::new();
        }
        let existing = &self.draft().trainer.required_protontricks;
        match check_prefix_dependency(&self.dependency_input, existing) {
            Ok(verb) => {
                self.dependency_input.clear();
                self.dependency_error = None;
                self.edit(ProfileField::PrefixDependencies, |d| {
                    d.trainer.required_protontricks.push(verb);
                })
            }
            Err(error) => {
                let message = error.message();
                self.signal(EditorSignal::Announce {
                    message: message.clone(),
                    assertive: true,
                });
                self.dependency_error = Some(message);
                Vec::new()
            }
        }
    }

    /// Whether `field` accepts edits: the profile name only until the
    /// profile is first saved (renames are a separate flow) and not while
    /// that save runs, and nothing while a load is replacing the profile.
    pub fn is_editable(&self, field: ProfileField) -> bool {
        if self.load == LoadState::Loading || self.art_busy(field) {
            return false;
        }
        match field {
            ProfileField::ProfileName => {
                !self.is_saving() && self.opened.as_ref().is_some_and(|o| o.name.is_none())
            }
            ProfileField::NetworkIsolation => !self.trainer_requires_network(),
            _ => true,
        }
    }

    /// The saved profile name; `None` for a new or no profile.
    pub fn saved_name(&self) -> Option<&str> {
        self.opened.as_ref().and_then(|o| o.name.as_deref())
    }

    /// Whether a profile is open.
    pub fn is_open(&self) -> bool {
        self.opened.is_some()
    }

    /// Current draft.
    pub fn draft(&self) -> &ProfileDraft {
        self.form.value()
    }

    /// Current Runner Method.
    pub fn method(&self) -> LaunchMethod {
        self.draft().runtime.launch_method
    }

    /// The trainer type catalog, or Classic's fallback while it is missing.
    pub fn trainer_types(&self) -> Vec<TrainerTypeOption> {
        match &self.context {
            Some(context) if !context.trainer_types.is_empty() => context.trainer_types.clone(),
            _ => TrainerTypeOption::fallback(),
        }
    }

    /// Whether the selected trainer type needs network access.
    pub fn trainer_requires_network(&self) -> bool {
        let id = self.draft().trainer.trainer_type.trim();
        self.context.as_ref().is_some_and(|context| {
            context
                .trainer_types
                .iter()
                .any(|entry| entry.id == id && entry.requires_network)
        })
    }
}
