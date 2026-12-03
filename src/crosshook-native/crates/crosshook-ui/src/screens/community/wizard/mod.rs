use std::rc::Rc;

use crosshook_view_model::community::wizard::{Effect, Intent, Resolution, Wizard};
use crosshook_view_model::profile::editor::{DiscoveryState, OpenTarget, ProfileField};
use crosshook_view_model::{ServiceError, ViewModel as _};
use crosshook_widgets::overlay::{
    DialogRole, DismissPolicy, ModalId, ModalSpec, Overlays, ToastSpec,
};
use gpui::{AppContext as _, Context, Entity, EventEmitter, ScrollHandle, Window};

use crate::bridge::community::{AppCommunity, PreparedImport};
use crate::bridge::{self, ProfileEditorIntent};
use crate::screens::profiles::editor::ProfileEditorView;

mod view;

pub(crate) struct ImportWizardClosed;

pub(crate) struct ImportWizard {
    port: Rc<AppCommunity>,
    review: PreparedImport,
    pub(super) editor: Entity<ProfileEditorView>,
    pub(super) model: Wizard,
    overlays: Overlays,
    modal: Option<ModalId>,
    pub(super) scroll: ScrollHandle,
}

impl EventEmitter<ImportWizardClosed> for ImportWizard {}

impl ImportWizard {
    pub(crate) fn new(
        port: Rc<AppCommunity>,
        review: PreparedImport,
        overlays: Overlays,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let runner = port.editor_for(&review, cx);
        let editor = cx.new(|cx| {
            let mut editor = ProfileEditorView::new(runner, window, cx);
            editor.set_overlays(overlays.clone());
            editor.open(OpenTarget::New, cx);
            editor
        });
        cx.observe(&editor, |_, _, cx| cx.notify()).detach();
        Self {
            port,
            review,
            editor,
            model: Wizard::default(),
            overlays,
            modal: None,
            scroll: ScrollHandle::new(),
        }
    }

    pub(crate) fn show(&mut self, cx: &mut Context<Self>) {
        let dismiss = cx.weak_entity();
        let closed = cx.weak_entity();
        let content = cx.weak_entity();
        let spec = ModalSpec::new("Community Import Wizard")
            .role(DialogRole::Dialog)
            .dismiss(DismissPolicy::DIALOG)
            .width(680.)
            .initial_focus("next")
            .on_dismiss_request(move |_, _, cx| {
                _ = dismiss.update(cx, |wizard, cx| wizard.send(Intent::Cancel, cx));
            })
            .on_dismiss(move |_, _, _, cx| {
                _ = closed.update(cx, |wizard, cx| {
                    wizard.modal = None;
                    cx.emit(ImportWizardClosed);
                });
            });
        self.modal = self.overlays.open_modal(
            spec,
            move |modal, focus, window, cx| view::build(&content, modal, focus, window, cx),
            cx,
        );
        if self.modal.is_none() {
            cx.emit(ImportWizardClosed);
        }
    }

    pub(super) fn send(&mut self, intent: Intent, cx: &mut Context<Self>) {
        let saved =
            matches!(intent, Intent::Saved(Ok(()))) && self.model.busy == Some(Effect::Save);
        let step = self.model.step;
        for effect in self.model.reduce(intent) {
            match effect {
                Effect::Resolve => self.resolve(cx),
                Effect::Validate => self.validate(cx),
                Effect::Save => self.save(cx),
                Effect::Close => {
                    if saved {
                        self.overlays
                            .toast(ToastSpec::success("Community profile imported"), cx);
                    }
                    if let Some(modal) = self.modal.take() {
                        self.overlays.close(modal, cx);
                    }
                }
            }
        }
        if self.model.step != step {
            self.scroll
                .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
        }
        cx.notify();
    }

    #[cfg(all(test, feature = "test-support"))]
    pub(crate) fn modal_id(&self) -> Option<ModalId> {
        self.modal
    }

    fn resolve(&mut self, cx: &mut Context<Self>) {
        let executable = self
            .editor
            .read(cx)
            .editor()
            .draft()
            .identity
            .executable_path
            .clone();
        let work = self.port.resolve_import(executable);
        bridge::call(cx, work, |wizard, result, cx| {
            let result = result.map(|report| {
                let fields_applied = wizard.editor.update(cx, |editor, cx| {
                    let mut count = 0;
                    let compatdata_missing = editor
                        .editor()
                        .draft()
                        .text(ProfileField::SteamCompatdataPath)
                        .is_some_and(|path| path.trim().is_empty());
                    let fields = [
                        (ProfileField::SteamAppId, &report.app_id),
                        (ProfileField::SteamCompatdataPath, &report.compatdata_path),
                        (ProfileField::RuntimePrefixPath, &report.compatdata_path),
                        (ProfileField::SteamProtonPath, &report.proton_path),
                    ];
                    for (field, discovered) in fields {
                        if field == ProfileField::RuntimePrefixPath && !compatdata_missing {
                            continue;
                        }
                        if discovered.state == DiscoveryState::Found
                            && !discovered.value.trim().is_empty()
                            && editor
                                .editor()
                                .draft()
                                .text(field)
                                .is_some_and(|old| old.trim().is_empty())
                        {
                            editor.send(
                                ProfileEditorIntent::SetText {
                                    field,
                                    value: discovered.value.clone(),
                                },
                                cx,
                            );
                            count += 1;
                        }
                    }
                    count
                });
                Resolution {
                    report,
                    fields_applied,
                }
            });
            wizard.send(Intent::Resolved(result), cx);
        })
        .detach();
    }

    fn validate(&mut self, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx).editor();
        let Some(base) = editor.base().cloned() else {
            self.send(Intent::Validated(Err(draft_unavailable())), cx);
            return;
        };
        let work = self.port.validate_import(base, editor.draft().clone());
        bridge::call(cx, work, |wizard, result, cx| {
            wizard.send(Intent::Validated(result), cx);
        })
        .detach();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx).editor();
        let Some(base) = editor.base().cloned() else {
            self.send(Intent::Saved(Err(draft_unavailable())), cx);
            return;
        };
        let work = self
            .port
            .save_import(self.review.clone(), base, editor.draft().clone());
        bridge::call(cx, work, |wizard, result, cx| {
            wizard.send(Intent::Saved(result), cx);
        })
        .detach();
    }

    pub(super) fn next(&self, cx: &gpui::App) -> Intent {
        let editor = self.editor.read(cx).editor();
        let draft = editor.draft();
        Intent::Next {
            ready: editor.base().is_some() && !draft.identity.name.trim().is_empty(),
            can_resolve: draft
                .text(ProfileField::ExecutablePath)
                .is_some_and(|path| !path.trim().is_empty()),
        }
    }
}

fn draft_unavailable() -> ServiceError {
    ServiceError::new(
        crosshook_view_model::ServiceErrorKind::Unavailable,
        "The import draft is unavailable.",
    )
}
