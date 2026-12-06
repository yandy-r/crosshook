//! The workspace's exchange actions (YAN-861; Classic `HeroProfileActionsBar`
//! "Preview and export" group plus the native-only legacy import and
//! known-good): Export TOML, Community Export, Import Legacy and Mark
//! Known-Good, and the favorite toggle when the host supplies favorites.
//!
//! State and flow live in the pure `ProfileExchange` view-model; this module
//! runs its effects: file dialogs through the portal flow
//! (`platform::dialogs::choose`, typed-path fallback included), the legacy
//! review through the profile review modal, service calls through the
//! bridge's `ProfileExchangePort`, and notices as toasts (exports offer
//! "Open folder"). Exports and known-good write pending edits first, so what
//! is exported or tagged is what the editor shows.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use crosshook_view_model::profile::editor::OpenTarget;
use crosshook_view_model::profile::exchange::{
    ExchangeAction, ExchangeEffect, ExchangeIntent, ExchangeNotice, LegacyReview, PickKind,
    PickSpec, ProfileExchange,
};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::overlay::ToastSpec;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::Tone;
use gpui::{App, Context, Task};

use super::actions::action_id;
use super::exchange_bar::exchange_id;
use super::{ProfileWorkspaceView, UNSAVED};
use crate::bridge::{call, PickedFile, ProfileExchangePort};
use crate::platform::dialogs::{self, FileDialogRequest, FileDialogs, FileFilter};
use crate::platform::links::LinkOpenError;
use crate::screens::profiles::review::{self, ReviewSpec};

/// Toast action id of "Open folder" after an export.
pub const OPEN_FOLDER_ACTION: &str = "profile-export-open-folder";

/// The favorite flag the host shows for the open profile (the Library owns
/// it; toggles go back through [`super::WorkspaceEvent::ToggleFavorite`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FavoriteState {
    /// Whether the open profile is a favorite.
    pub is_favorite: bool,
    /// Whether favorites can be stored (metadata available).
    pub available: bool,
}

/// The exchange services and the flow in progress.
pub(super) struct ExchangeHost {
    port: Rc<dyn ProfileExchangePort>,
    dialogs: Rc<dyn FileDialogs>,
    model: ProfileExchange<PickedFile>,
    /// The file dialog flow; dropping it abandons the dialog.
    pick: Option<Task<()>>,
}

impl ExchangeHost {
    pub(super) fn new(port: Rc<dyn ProfileExchangePort>, dialogs: Rc<dyn FileDialogs>) -> Self {
        let model = ProfileExchange::new(port.metadata_available());
        Self {
            port,
            dialogs,
            model,
            pick: None,
        }
    }

    /// The view-model, for the bar.
    pub(super) fn model(&self) -> &ProfileExchange<PickedFile> {
        &self.model
    }
}

impl ProfileWorkspaceView {
    /// Enables the exchange actions over `port`, with file dialogs from
    /// `dialogs`.
    pub fn attach_exchange(
        &mut self,
        port: impl ProfileExchangePort,
        dialogs: Rc<dyn FileDialogs>,
        cx: &mut Context<Self>,
    ) {
        self.exchange = Some(ExchangeHost::new(Rc::new(port), dialogs));
        cx.notify();
    }

    /// Shows the favorite toggle with `state`; `None` hides it (no Library
    /// host, e.g. the standalone gallery).
    pub fn set_favorite(&mut self, state: Option<FavoriteState>, cx: &mut Context<Self>) {
        self.favorite = state;
        cx.notify();
    }

    /// The favorite state shown, if any.
    pub fn favorite(&self) -> Option<FavoriteState> {
        self.favorite
    }

    /// Asks the host to flip the open profile's favorite flag (the Library's
    /// optimistic toggle; metadata only, no health re-validation).
    pub fn request_toggle_favorite(&mut self, cx: &mut Context<Self>) {
        if !self.favorite.is_some_and(|state| state.available) {
            return;
        }
        let Some(name) = self.actionable(cx) else {
            return;
        };
        // The host's Library toggle is optimistic and pushes the new state
        // back with `set_favorite` (reverted there if the save fails).
        cx.emit(super::WorkspaceEvent::ToggleFavorite(name));
    }

    /// The exchange view-model, when attached.
    pub fn exchange(&self) -> Option<&ProfileExchange<PickedFile>> {
        self.exchange.as_ref().map(ExchangeHost::model)
    }

    /// Starts `action` on the open profile. Exports and known-good write
    /// pending edits first; the import needs no open profile.
    pub fn request_exchange(&mut self, action: ExchangeAction, cx: &mut Context<Self>) {
        let Some(host) = &self.exchange else {
            return;
        };
        if host.model.busy().is_some() || self.busy.is_some() {
            return;
        }
        if action == ExchangeAction::ImportLegacy {
            self.exchange_send(
                ExchangeIntent::Start {
                    action,
                    profile: None,
                },
                cx,
            );
            return;
        }
        let Some(name) = self.actionable(cx) else {
            return;
        };
        let weak = cx.weak_entity();
        self.editor.update(cx, |editor, cx| {
            editor.settle_then(cx, move |_, saved, cx| {
                cx.defer(move |cx| {
                    weak.update(cx, |view, cx| {
                        // A rename, delete or switch may have started while
                        // pending edits were written: act only on the same,
                        // still idle profile.
                        let same = view.actionable(cx).as_deref() == Some(name.as_str());
                        if saved && !same {
                            return;
                        }
                        if saved {
                            view.exchange_send(
                                ExchangeIntent::Start {
                                    action,
                                    profile: Some(name),
                                },
                                cx,
                            );
                        } else {
                            view.toast_error(UNSAVED.to_owned(), cx);
                        }
                    })
                    .ok();
                });
            });
        });
    }

    /// Reduces `intent` and runs the effects it returns.
    pub(super) fn exchange_send(
        &mut self,
        intent: ExchangeIntent<PickedFile>,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self.exchange.as_mut() else {
            return;
        };
        let running = host.model.busy();
        let effects = host.model.reduce(intent);
        let finished = running.filter(|_| host.model.busy().is_none());
        cx.notify();
        for effect in effects {
            self.run_exchange_effect(effect, cx);
        }
        // The bar was disabled while the action ran: give focus back to the
        // button that started it.
        if let Some(action) = finished {
            let id = action_id(exchange_id(action));
            self.editor
                .update(cx, |editor, cx| editor.focus_when_ready(id.into(), cx));
        }
    }

    fn run_exchange_effect(&mut self, effect: ExchangeEffect<PickedFile>, cx: &mut Context<Self>) {
        let Some(host) = &self.exchange else {
            return;
        };
        let port = host.port.clone();
        match effect {
            ExchangeEffect::PickFile(spec) => self.pick_file(spec, cx),
            ExchangeEffect::PreviewLegacy(path) => {
                call(
                    cx,
                    port.preview_legacy(path),
                    |view: &mut Self, result, cx| {
                        view.exchange_send(ExchangeIntent::LegacyPreviewed(result), cx);
                    },
                )
                .detach();
            }
            ExchangeEffect::ReviewLegacy(review) => self.review_legacy(review, cx),
            ExchangeEffect::ImportLegacy { path, fingerprint } => {
                call(
                    cx,
                    port.import_legacy(path, fingerprint),
                    |view: &mut Self, result, cx| {
                        view.exchange_send(ExchangeIntent::Finished(result.map(Some)), cx);
                    },
                )
                .detach();
            }
            ExchangeEffect::ExportToml {
                profile,
                path,
                mode,
            } => {
                let work = port.export_toml(profile, path, mode);
                self.finish_export(work, cx);
            }
            ExchangeEffect::ExportCommunity {
                profile,
                path,
                mode,
            } => {
                let work = port.export_community(profile, path, mode);
                self.finish_export(work, cx);
            }
            ExchangeEffect::MarkKnownGood { profile } => {
                call(
                    cx,
                    port.mark_known_good(profile),
                    |view: &mut Self, result, cx| {
                        view.exchange_send(ExchangeIntent::Finished(result.map(|()| None)), cx);
                    },
                )
                .detach();
            }
            ExchangeEffect::Notify(notice) => self.notify_exchange(notice, cx),
        }
    }

    fn finish_export(
        &mut self,
        work: crate::bridge::LocalFuture<Result<(), crosshook_view_model::ServiceError>>,
        cx: &mut Context<Self>,
    ) {
        call(cx, work, |view: &mut Self, result, cx| {
            view.exchange_send(ExchangeIntent::Finished(result.map(|()| None)), cx);
        })
        .detach();
    }

    fn pick_file(&mut self, spec: PickSpec, cx: &mut Context<Self>) {
        let Some(host) = &self.exchange else {
            return;
        };
        let dialogs = host.dialogs.clone();
        let request = file_request(&spec);
        let picked = Rc::new(Cell::new(false));
        let weak = cx.weak_entity();
        let flow = {
            let picked = picked.clone();
            let weak = weak.clone();
            dialogs::choose_with_access(
                dialogs,
                &self.overlays,
                request,
                move |paths, mode, cx| {
                    picked.set(true);
                    let intent = paths
                        .into_iter()
                        .next()
                        .map_or(ExchangeIntent::PickCancelled, |path| {
                            ExchangeIntent::Picked(path, mode)
                        });
                    weak.update(cx, |view, cx| view.exchange_send(intent, cx))
                        .ok();
                },
                cx,
            )
        };
        // `choose` never answers a cancelled or unresolved pick: end the flow
        // once the dialog flow is over without a path.
        let watcher = cx.spawn(async move |_, cx| {
            flow.await;
            if !picked.get() {
                weak.update(cx, |view, cx| {
                    view.exchange_send(ExchangeIntent::PickCancelled, cx);
                })
                .ok();
            }
        });
        if let Some(host) = self.exchange.as_mut() {
            host.pick = Some(watcher);
        }
    }

    fn review_legacy(&mut self, review: LegacyReview, cx: &mut Context<Self>) {
        let spec = ReviewSpec {
            title: "Import legacy profile?".to_owned(),
            status: "Creates a new profile".to_owned(),
            tone: Tone::Accent,
            rows: review.rows,
            description: format!(
                "CrossHook converts the legacy file and saves it as ‘{}’. The legacy file is not changed.",
                one_line(&review.name, 80)
            ),
            confirm_label: "Import Profile".to_owned(),
            destructive: false,
        };
        let weak = cx.weak_entity();
        let opened = review::open(
            &self.overlays,
            spec,
            move |confirmed, _, cx| {
                weak.update(cx, |view, cx| {
                    view.exchange_send(ExchangeIntent::LegacyReviewed(confirmed), cx);
                })
                .ok();
            },
            cx,
        );
        if opened.is_none() {
            self.exchange_send(ExchangeIntent::LegacyReviewed(false), cx);
            self.toast_error("Close the open dialog first.".to_owned(), cx);
        }
    }

    fn notify_exchange(&mut self, notice: ExchangeNotice<PickedFile>, cx: &mut Context<Self>) {
        let title = one_line(&notice.title(), 120);
        match notice {
            ExchangeNotice::Exported { path, .. } => {
                let name = path
                    .host_path()
                    .file_name()
                    .map(|name| one_line(&name.to_string_lossy(), 80))
                    .unwrap_or_default();
                let spec = ToastSpec::success(title).body(format!("Saved as {name}."));
                let weak = cx.weak_entity();
                let access_path = path.into_access_path();
                self.overlays.toast_with_action(
                    spec,
                    OPEN_FOLDER_ACTION,
                    "Open folder",
                    move |_, _, _, cx| {
                        weak.update(cx, |view, cx| view.open_folder(access_path, cx))
                            .ok();
                    },
                    cx,
                );
            }
            ExchangeNotice::Imported { name } => {
                // A host that owns selection (Hero) keeps its profile open: the import may
                // belong to another game, and it shows up in the Library on its own.
                if self.host_selects_profile {
                    self.overlays.toast(
                        ToastSpec::success(title).body("It is now in the Library."),
                        cx,
                    );
                    return;
                }
                self.open(OpenTarget::Existing(name), cx);
                self.overlays.toast(ToastSpec::success(title), cx);
            }
            ExchangeNotice::MarkedKnownGood { .. } => {
                self.overlays.toast(
                    ToastSpec::success(title)
                        .body("Its newest saved configuration is now the known-good one."),
                    cx,
                );
            }
            ExchangeNotice::NameTaken { .. } => {
                self.overlays.toast(
                    ToastSpec::error(title).body(
                        "Rename or delete that profile first. Import never replaces a profile.",
                    ),
                    cx,
                );
            }
            ExchangeNotice::Failed { message, .. } => {
                self.overlays
                    .toast(ToastSpec::error(title).body(one_line(&message, 200)), cx);
            }
        }
    }

    /// "Open folder" on an export toast: shows the folder holding `path`.
    fn open_folder(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(host) = &self.exchange else {
            return;
        };
        let open = host.port.open_folder(path, cx);
        let overlays = self.overlays.clone();
        cx.spawn(async move |_, cx: &mut gpui::AsyncApp| {
            if let Err(error) = open.await {
                cx.update(|cx: &mut App| {
                    overlays.toast(open_folder_error(error), cx);
                });
            }
        })
        .detach();
    }
}

/// Fixed, path-free text for a failed "Open folder".
fn open_folder_error(error: LinkOpenError) -> ToastSpec {
    let body = match error {
        LinkOpenError::PortalUnavailable => {
            "The system file manager handler (xdg-desktop-portal) is not available."
        }
        LinkOpenError::NotAllowed | LinkOpenError::Failed => {
            "The system file manager handler reported an error."
        }
    };
    ToastSpec::error("Could not open the folder").body(body)
}

/// The portal request for `spec`.
fn file_request(spec: &PickSpec) -> FileDialogRequest {
    let request = match &spec.kind {
        PickKind::Save { suggested_name } => {
            FileDialogRequest::save_file(spec.title, Some(suggested_name))
        }
        PickKind::Open => FileDialogRequest::open_file(spec.title),
    };
    request.filter(FileFilter::new(spec.filter_label, &[spec.extension]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::dialogs::DialogKind;

    #[test]
    fn requests_carry_the_suggested_name_and_one_filter() {
        let request = file_request(&PickSpec {
            title: "Export profile as TOML",
            kind: PickKind::Save {
                suggested_name: "elden-ring.toml".into(),
            },
            filter_label: "TOML profile",
            extension: "toml",
        });
        assert_eq!(
            request.kind,
            DialogKind::SaveFile {
                suggested_name: Some("elden-ring.toml".into())
            }
        );
        assert_eq!(
            request.filters,
            [FileFilter::new("TOML profile", &["toml"])]
        );
        assert_eq!(request.recent, None, "exports are not recent game files");

        let open = file_request(&PickSpec {
            title: "Import legacy profile",
            kind: PickKind::Open,
            filter_label: "Legacy profile",
            extension: "profile",
        });
        assert_eq!(open.kind, DialogKind::OpenFile { multiple: false });
    }
}
