use crosshook_view_model::install::{LutrisImportIntent, LUTRIS_BUTTON_LABEL};
use crosshook_view_model::ServiceError;
use crosshook_widgets::focus::{A11y, Focusable, Role, Zone};
use crosshook_widgets::form::{Field, FieldStatus};
use crosshook_widgets::theme::{styles, Theme};
use gpui::{
    div, AnyElement, AnyWindowHandle, AppContext as _, Context, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::Shell;
use crate::bridge::community::PreparedImport;
use crate::bridge::{self, LocalFuture};
use crate::platform::dialogs::FileDialogs;
use crate::screens::community::{
    build_community, BrowseScreen, ExportClosed, ExportPicker, ImportWizard, ImportWizardClosed,
    ProfileChosen,
};
use crate::shell::Route;

#[derive(Default)]
pub(super) struct ImportFlow {
    wizard: Option<Entity<ImportWizard>>,
    pending: bool,
    error: Option<ServiceError>,
}

impl Shell {
    pub(super) fn community_page(&self) -> Option<&Entity<BrowseScreen>> {
        (self.route() == Route::Community)
            .then_some(self.community.as_ref())
            .flatten()
    }

    pub(super) fn ensure_community(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.route() != Route::Community || self.community.is_some() {
            return;
        }
        if let Some(port) = self.host.community.clone() {
            let screen = cx.new(|cx| BrowseScreen::new(port, window, cx));
            let handle = window.window_handle();
            cx.subscribe(&screen, move |shell, _, chosen: &ProfileChosen, cx| {
                let Some(port) = &shell.host.community else {
                    return;
                };
                if !shell.community_import.pending && shell.community_import.wizard.is_none() {
                    let prepare = port.prepare_catalog(chosen.0.clone());
                    shell.prepare_community_import(
                        Box::pin(async move { prepare.await.map(Some) }),
                        handle,
                        cx,
                    );
                }
            })
            .detach();
            cx.observe(&screen, |shell, _, cx| {
                if shell.route() == Route::Community {
                    cx.notify();
                }
            })
            .detach();
            self.community = Some(screen);
        }
    }

    pub(super) fn build_community(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let screen = self.community_page()?.clone();
        self.focus.track_scroll(&self.page_scroll, |id| {
            id.as_str().starts_with("community.")
        });
        let browse = build_community(&screen, &mut self.focus, window, cx);
        let import = self.community_import_control(theme, window, cx);
        let lutris = self.community_lutris_control(theme, window, cx);
        let export = self.community_export_control(theme, window, cx);
        let lutris_status = self.install.as_ref().and_then(|install| {
            crate::screens::install::lutris_status(install, "community.import", theme, cx)
        });
        Some(
            div()
                .id("community.page")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.page_scroll)
                .p(theme.spacing(16.0))
                .flex()
                .flex_col()
                .gap(theme.spacing(12.0))
                .child(browse)
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(theme.spacing(12.0))
                        .child(import)
                        .children(lutris)
                        .child(export),
                )
                .children(lutris_status)
                .into_any_element(),
        )
    }

    fn community_export_control(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label = "Export profile…";
        let disabled = self.community_export.is_some();
        let face = styles::button(
            theme,
            styles::ButtonVariant::Secondary,
            styles::ButtonSize::Compact,
        )
        .apply(div().id("button-face"), !disabled)
        .flex()
        .items_center()
        .child(label);
        let me = self.me.clone();
        Focusable::new(
            "community.export",
            Zone::Content,
            A11y::new(Role::Button, label),
            face,
        )
        .disabled(disabled)
        .on_activate(move |_, cx| {
            _ = me.update(cx, |shell, cx| {
                if let Some(port) = &shell.host.community {
                    let dialogs = port.export_dialogs();
                    shell.open_community_export(dialogs, cx);
                }
            });
        })
        .build(&mut self.focus, window, cx)
    }

    fn open_community_export(
        &mut self,
        dialogs: std::rc::Rc<dyn FileDialogs>,
        cx: &mut Context<Self>,
    ) {
        if self.community_export.is_some() {
            return;
        }
        if let Some(port) = self.host.community.clone() {
            let picker = cx.new(|cx| ExportPicker::new(port, dialogs, self.overlays.clone(), cx));
            cx.observe(&picker, |_, _, cx| cx.notify()).detach();
            cx.subscribe(&picker, |shell, _, _: &ExportClosed, cx| {
                shell.community_export = None;
                cx.notify();
            })
            .detach();
            self.community_export = Some(picker.clone());
            picker.update(cx, ExportPicker::show);
        }
        cx.notify();
    }

    fn community_import_control(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Field {
        let label = "Import from JSON";
        let id = "community.import.file";
        let me = self.me.clone();
        let disabled = self.community_import.pending || self.community_import.wizard.is_some();
        let face = styles::button(
            theme,
            styles::ButtonVariant::Secondary,
            styles::ButtonSize::Compact,
        )
        .apply(div().id("button-face"), !disabled)
        .flex()
        .items_center()
        .child(label);
        let control = Focusable::new(id, Zone::Content, A11y::new(Role::Button, label), face)
            .disabled(disabled)
            .on_activate(move |window, cx| {
                _ = me.update(cx, |shell, cx| {
                    if let Some(port) = &shell.host.community {
                        let pick = port.pick_import(cx);
                        shell.prepare_community_import(pick, window.window_handle(), cx);
                    }
                });
            })
            .build(&mut self.focus, window, cx);
        Field::new(id, "Profile source")
            .status(FieldStatus {
                error: self
                    .community_import
                    .error
                    .as_ref()
                    .map(|error| error.message.clone().into()),
                dirty: false,
            })
            .child(control)
    }

    /// Classic's "Import from Lutris" beside "Import JSON": opens the
    /// Lutris import (the Install page's flow and modal) in place, over
    /// the Community page. Drawn only when the install host has a Lutris
    /// port; it stays focusable while busy (the modal saves this focus,
    /// and `Open` is a no-op outside Idle).
    fn community_lutris_control(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.host.install.as_ref()?.lutris.as_ref()?;
        let label = self
            .install
            .as_ref()
            .map_or(LUTRIS_BUTTON_LABEL, |install| {
                install.read(cx).lutris_model().button_label()
            });
        let id = "community.import.lutris";
        let me = self.me.clone();
        // A JSON import in progress holds the import slot (Classic disables
        // the button while importing).
        let disabled = self.community_import.pending || self.community_import.wizard.is_some();
        let face = styles::button(
            theme,
            styles::ButtonVariant::Secondary,
            styles::ButtonSize::Compact,
        )
        .apply(div().id("button-face"), !disabled)
        .flex()
        .items_center()
        .child(label);
        Some(
            Focusable::new(id, Zone::Content, A11y::new(Role::Button, label), face)
                .disabled(disabled)
                .on_activate(move |window, cx| {
                    _ = me.update(cx, |shell, cx| {
                        if let Some(install) = shell.install_screen(window, cx) {
                            install.update(cx, |install, cx| {
                                install.send_lutris(LutrisImportIntent::Open, cx);
                            });
                        }
                    });
                })
                .build(&mut self.focus, window, cx),
        )
    }

    fn prepare_community_import(
        &mut self,
        work: LocalFuture<Result<Option<PreparedImport>, ServiceError>>,
        window: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        self.community_import.pending = true;
        self.community_import.error = None;
        bridge::call(cx, work, move |shell, result, cx| {
            shell.community_import.pending = false;
            if shell.route() == Route::Community {
                match result {
                    Ok(Some(review)) => {
                        // Opening the editor needs the current Window. Defer so the
                        // effect's Shell update finishes before opening it.
                        let me = cx.weak_entity();
                        cx.defer(move |cx| {
                            _ = window.update(cx, |_, window, cx| {
                                _ = me.update(cx, |shell, cx| {
                                    shell.open_community_import(review, window, cx);
                                });
                            });
                        });
                    }
                    Ok(None) => {}
                    Err(error) => shell.community_import.error = Some(error),
                }
            }
            cx.notify();
        })
        .detach();
        cx.notify();
    }

    fn open_community_import(
        &mut self,
        review: PreparedImport,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.route() != Route::Community || self.community_import.wizard.is_some() {
            return;
        }
        if let Some(port) = self.host.community.clone() {
            let wizard =
                cx.new(|cx| ImportWizard::new(port, review, self.overlays.clone(), window, cx));
            cx.observe(&wizard, |_, _, cx| cx.notify()).detach();
            cx.subscribe(&wizard, |shell, _, _: &ImportWizardClosed, cx| {
                shell.community_import.wizard = None;
                cx.notify();
            })
            .detach();
            self.community_import.wizard = Some(wizard.clone());
            wizard.update(cx, ImportWizard::show);
        }
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
