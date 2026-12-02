//! Async helper handlers of [`ProfileEditor`]: Proton discovery, the file
//! chooser and Steam auto-populate.

use std::fmt::Debug;

use super::autopopulate::{AutoPopulateState, AutoPopulateTarget};
use super::fields::ProfileField;
use super::intents::{EditorEffect, EditorSignal, RequestId};
use super::reduce::{ProfileEditor, ProtonInstalls, PICKER_FALLBACK};
use super::sections::runtime::steam_client_install_path;
use super::state::{proton_install_labels, sort_proton_installs, ProtonInstallOption};
use crate::error::{ServiceError, ServiceErrorKind};
use crate::launch::LaunchMethod;

impl<B: Clone + Debug + PartialEq> ProfileEditor<B> {
    /// The effective Steam client root (Classic `effectiveSteamClientInstallPath`
    /// of the Hero editor): the context's default client path, else the one
    /// derived from the Steam prefix path (`deriveSteamClientInstallPath`);
    /// `None` when neither is known and the backend picks its default.
    pub fn effective_steam_client_install_path(&self) -> Option<String> {
        let default = self
            .context
            .as_ref()
            .map(|c| c.default_steam_client_install_path.trim().to_owned())
            .unwrap_or_default();
        let root = if default.is_empty() {
            steam_client_install_path(&self.draft().runtime.steam_compatdata_path)
        } else {
            default
        };
        (!root.is_empty()).then_some(root)
    }

    /// Requests installs once the context and a profile are both there;
    /// unless `force`d, only when the search root changed.
    pub(super) fn request_proton_installs(&mut self, force: bool) -> Vec<EditorEffect<B>> {
        if self.context.is_none() || self.opened.is_none() {
            return Vec::new();
        }
        let root = self.effective_steam_client_install_path();
        if !force && self.proton_root.as_ref() == Some(&root) {
            return Vec::new();
        }
        self.proton_root = Some(root.clone());
        let request = self.request_id();
        self.proton_request = Some(request);
        self.proton = match std::mem::take(&mut self.proton) {
            ProtonInstalls::Loaded(installs, labels)
            | ProtonInstalls::Loading(installs, labels) => {
                ProtonInstalls::Loading(installs, labels)
            }
            _ => ProtonInstalls::Loading(Vec::new(), Vec::new()),
        };
        vec![EditorEffect::ListProtonInstalls {
            request,
            steam_client_install_path: root,
        }]
    }

    pub(super) fn proton_loaded(
        &mut self,
        request: RequestId,
        result: Result<Vec<ProtonInstallOption>, ServiceError>,
    ) {
        if self.proton_request != Some(request) {
            return;
        }
        self.proton_request = None;
        self.proton = match result {
            Ok(mut installs) => {
                sort_proton_installs(&mut installs);
                let labels = proton_install_labels(&installs);
                ProtonInstalls::Loaded(installs, labels)
            }
            Err(error) => {
                // Let the next trigger (load, blur, pick) try again.
                self.proton_root = None;
                if error.kind == ServiceErrorKind::Cancelled {
                    ProtonInstalls::Idle
                } else {
                    ProtonInstalls::Failed(error.message)
                }
            }
        };
    }

    pub(super) fn browse(&mut self, field: ProfileField) -> Vec<EditorEffect<B>> {
        let Some(spec) = field.picker(self.method()) else {
            return Vec::new();
        };
        if self.opened.is_none() || self.pick_request.is_some() {
            return Vec::new();
        }
        let request = self.request_id();
        self.pick_request = Some(request);
        self.picker_notice = None;
        vec![EditorEffect::PickPath {
            request,
            field,
            spec,
        }]
    }

    pub(super) fn path_picked(
        &mut self,
        request: RequestId,
        field: ProfileField,
        result: Result<Option<String>, ServiceError>,
    ) -> Vec<EditorEffect<B>> {
        if self.pick_request != Some(request) {
            return Vec::new();
        }
        self.pick_request = None;
        match result {
            Ok(Some(path)) if !path.is_empty() => {
                self.set_text(field, path);
                if field == ProfileField::SteamCompatdataPath {
                    // A commit of the prefix path: the Proton list and the
                    // runtime suggestion follow the new Steam root.
                    let mut effects = self.request_proton_installs(false);
                    effects.extend(self.sync_proton_suggestion());
                    return effects;
                }
            }
            Ok(_) => {}
            Err(error) if error.kind == ServiceErrorKind::Cancelled => {}
            Err(error) => {
                let message = format!("{} {PICKER_FALLBACK}", error.message);
                self.signal(EditorSignal::Announce {
                    message: message.clone(),
                    assertive: true,
                });
                self.picker_notice = Some((field, message));
            }
        }
        Vec::new()
    }

    pub(super) fn run_autopopulate(&mut self) -> Vec<EditorEffect<B>> {
        let draft = self.draft();
        if self.opened.is_none()
            || draft.runtime.launch_method != LaunchMethod::SteamApplaunch
            || draft.identity.executable_path.trim().is_empty()
            || self.autopopulate == AutoPopulateState::Scanning
        {
            return Vec::new();
        }
        let game_path = draft.identity.executable_path.clone();
        let root = steam_client_install_path(&draft.runtime.steam_compatdata_path);
        let request = self.request_id();
        self.autopopulate_request = Some(request);
        self.autopopulate = AutoPopulateState::Scanning;
        vec![EditorEffect::AutoPopulate {
            request,
            game_path,
            steam_client_install_path: root,
        }]
    }

    pub(super) fn apply_autopopulate(
        &mut self,
        target: AutoPopulateTarget,
    ) -> Vec<EditorEffect<B>> {
        let card = self.autopopulate_card(target);
        if !card.can_apply {
            return Vec::new();
        }
        let field = match target {
            AutoPopulateTarget::AppId => ProfileField::SteamAppId,
            AutoPopulateTarget::CompatdataPath => ProfileField::SteamCompatdataPath,
            AutoPopulateTarget::ProtonPath => ProfileField::SteamProtonPath,
        };
        self.set_text(field, card.proposed);
        // An applied value is a commit of that field: the hints that read
        // it re-check now, never per keystroke.
        let mut effects = Vec::new();
        if field == ProfileField::SteamCompatdataPath {
            effects.extend(self.request_proton_installs(false));
            effects.extend(self.sync_proton_suggestion());
        }
        if field == ProfileField::SteamAppId {
            effects.extend(self.hints_sync_umu_and_metadata());
        }
        effects
    }
}
