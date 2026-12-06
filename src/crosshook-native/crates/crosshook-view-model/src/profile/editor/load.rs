//! Load handling of [`ProfileEditor`]: opening a profile, the load answer
//! (fresh, failed, and the post-save reload that keeps later edits), and
//! the editor context. A load also re-checks the Proton installs and the
//! advisory hints (`hints`) for the draft it shows.

use std::fmt::Debug;

use super::autopopulate::AutoPopulateState;
use super::fields::EditorSection;
use super::intents::{EditorEffect, EditorSignal, LoadedProfile, OpenTarget, RequestId};
use super::reduce::{LoadState, Opened, ProfileEditor};
use super::state::EditorContext;
use crate::error::{ServiceError, ServiceErrorKind};

impl<B: Clone + Debug + PartialEq> ProfileEditor<B> {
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
        self.hints_opened();
        vec![match target {
            OpenTarget::Existing(name) => EditorEffect::LoadProfile { request, name },
            OpenTarget::New => EditorEffect::CreateProfile { request },
        }]
    }

    pub(in crate::profile::editor) fn loaded(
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
                // The game's gamescope is read-only here (the trainer's
                // derived config is built from it): follow the file.
                let game = profile.draft.trainer.game_gamescope.clone();
                let mut baseline = self.form.baseline().clone();
                let mut value = self.form.value().clone();
                baseline.trainer.game_gamescope = game.clone();
                value.trainer.game_gamescope = game;
                self.form.rebase_with(baseline, value);
                self.opened = Some(Opened {
                    name: profile.name,
                    base: profile.base,
                });
                self.load = LoadState::Ready;
                self.hints_loaded()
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
                let mut effects = self.request_proton_installs(false);
                effects.extend(self.hints_loaded());
                effects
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

    pub(in crate::profile::editor) fn context_loaded(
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
            // A refresh that failed keeps what the editor already knows.
            Err(_) if self.context.is_some() => return Vec::new(),
            Err(error) => EditorContext {
                configured_steam_client_install_path: String::new(),
                discovered_steam_client_path: String::new(),
                has_writable_proton_install_root: false,
                trainer_types: Vec::new(),
                trainer_types_error: Some(error.message),
                global_umu_preference: super::sections::UmuPreference::Auto,
                offline_mode: false,
                has_steamgriddb_api_key: false,
                profile_names: Vec::new(),
            },
        };
        let default_changed = self.context.as_ref().is_some_and(|previous| {
            previous.discovered_steam_client_path != context.discovered_steam_client_path
        });
        if default_changed {
            self.suggestion.reset();
        }
        self.context = Some(context);
        let mut effects = self.request_proton_installs(default_changed);
        effects.extend(self.hints_context_loaded());
        effects
    }
}
