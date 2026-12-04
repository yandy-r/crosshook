//! Diagnostic Export (Classic `DiagnosticExportSection`): redact toggle,
//! then the portal save dialog (typed-path fallback when the portal is
//! missing), the export off the UI thread, and Open folder / Copy path.
//!
//! State lives in [`DiagnosticsModel`]. The save dialog, Open folder and
//! Copy path need gpui, so this module runs those effects itself and hands
//! only the export to the host's runner.

use crosshook_view_model::file_dialog::SaveMode;
use crosshook_view_model::settings::diagnostics::{
    DiagnosticsEffect, DiagnosticsIntent, DiagnosticsModel, ExportPhase,
};
use crosshook_view_model::settings::SettingsSection;
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::overlay::ToastSpec;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, Context, IntoElement as _, ParentElement as _, SharedString, Styled as _,
    Window,
};

use super::prefix_storage::{danger, muted};
use super::SettingsScreen;
use crate::bridge::stall;
use crate::platform::dialogs::{self, FileDialogRequest, FileFilter};
use crate::platform::links::LinkOpenError;

/// Focus ids of the section's controls.
pub const REDACT_ID: &str = "settings.diagnostics.redact";
pub const EXPORT_ID: &str = "settings.diagnostics.export";
pub const OPEN_FOLDER_ID: &str = "settings.diagnostics.open-folder";
pub const COPY_PATH_ID: &str = "settings.diagnostics.copy-path";

impl SettingsScreen {
    /// Reduces a Diagnostic Export intent and runs its effects: the save
    /// dialog, Open folder and Copy path here, the export through the host.
    pub fn diagnostics_send(&mut self, intent: DiagnosticsIntent, cx: &mut Context<Self>) {
        let Some(host) = self.diagnostics.clone() else {
            return;
        };
        let effects = stall::time_update(std::any::type_name::<DiagnosticsModel>(), || {
            self.diagnostics_vm.reduce(intent)
        });
        cx.notify();
        for effect in effects {
            match effect {
                DiagnosticsEffect::ChooseDestination { suggested_name } => {
                    self.choose_export_file(suggested_name, cx);
                }
                DiagnosticsEffect::OpenFolder(path) => {
                    let open = (host.open_folder)(path, cx);
                    let overlays = self.overlays.clone();
                    cx.spawn(async move |_, cx| {
                        if let Err(error) = open.await {
                            cx.update(|cx| overlays.toast(open_folder_error(error), cx));
                        }
                    })
                    .detach();
                }
                DiagnosticsEffect::CopyPath(path) => {
                    host.clipboard.write_text(&path.display().to_string(), cx);
                    self.overlays
                        .toast(ToastSpec::success("Bundle path copied"), cx);
                }
                export @ DiagnosticsEffect::Export { .. } => {
                    crate::bridge::call(cx, host.runner.run(export), |view, answer, cx| {
                        if let Some(intent) = answer {
                            view.diagnostics_send(intent, cx);
                        }
                    })
                    .detach();
                }
            }
        }
    }

    /// The model (tests).
    pub fn diagnostics_model(&self) -> &DiagnosticsModel {
        &self.diagnostics_vm
    }

    /// Opens the save dialog; a pick answers `DestinationChosen(Some)`, and
    /// a flow that ends without one (cancel, unresolved pick) answers `None`.
    fn choose_export_file(&mut self, suggested_name: &'static str, cx: &mut Context<Self>) {
        let request =
            FileDialogRequest::save_file("Export diagnostic bundle", Some(suggested_name))
                .filter(FileFilter::new("Diagnostic bundles (.tar.gz)", &["gz"]));
        let me = cx.entity().downgrade();
        let picked = me.clone();
        let flow = dialogs::choose(
            self.dialogs.clone(),
            &self.overlays,
            request,
            move |paths, mode, cx| {
                let choice = paths
                    .into_iter()
                    .next()
                    .map(|path| (path, mode == SaveMode::Replace));
                picked
                    .update(cx, |view, cx| {
                        view.diagnostics_send(DiagnosticsIntent::DestinationChosen(choice), cx);
                    })
                    .ok();
            },
            cx,
        );
        self.export_pick = Some(cx.spawn(async move |_, cx| {
            flow.await;
            me.update(cx, |view, cx| {
                view.export_pick = None;
                if view.diagnostics_vm.phase() == ExportPhase::Choosing {
                    view.diagnostics_send(DiagnosticsIntent::DestinationChosen(None), cx);
                }
            })
            .ok();
        }));
    }

    pub(super) fn diagnostics_section(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut rows = vec![muted(
            theme,
            "Export a diagnostic bundle with system info, profiles, logs, Steam diagnostics and the native UI's logs and renderer info as one .tar.gz archive. Attach it to GitHub issues for faster troubleshooting. The SteamGridDB key is never included.",
        )];
        if self.diagnostics.is_none() {
            rows.push(muted(
                theme,
                "Diagnostic export is unavailable in this build.",
            ));
            return self.section_card(
                theme,
                "Diagnostic Export",
                SettingsSection::DiagnosticExport,
                focus,
                window,
                cx,
                rows,
            );
        }
        let phase = self.diagnostics_vm.phase();
        rows.push(self.redact_row(theme, phase == ExportPhase::Idle, focus, window, cx));
        let label = match phase {
            ExportPhase::Idle => "Export Diagnostic Bundle…",
            ExportPhase::Choosing => "Choosing a file…",
            ExportPhase::Exporting => "Exporting…",
        };
        rows.push(self.screen_button(
            EXPORT_ID.to_owned(),
            label.to_owned(),
            ButtonVariant::Secondary,
            phase == ExportPhase::Idle,
            |view, cx| view.diagnostics_send(DiagnosticsIntent::Export, cx),
            focus,
            window,
            cx,
        ));
        if let Some(error) = self.diagnostics_vm.error() {
            rows.push(danger(theme, format!("Export failed: {error}")));
        }
        if let Some(done) = self.diagnostics_vm.done().cloned() {
            rows.push(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .child(SharedString::from(format!(
                        "Bundle saved to {}",
                        done.display
                    )))
                    .into_any_element(),
            );
            let actions = div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(8.0))
                .child(self.screen_button(
                    OPEN_FOLDER_ID.to_owned(),
                    "Open folder".to_owned(),
                    ButtonVariant::Ghost,
                    true,
                    |view, cx| view.diagnostics_send(DiagnosticsIntent::OpenFolder, cx),
                    focus,
                    window,
                    cx,
                ))
                .child(self.screen_button(
                    COPY_PATH_ID.to_owned(),
                    "Copy path".to_owned(),
                    ButtonVariant::Ghost,
                    true,
                    |view, cx| view.diagnostics_send(DiagnosticsIntent::CopyPath, cx),
                    focus,
                    window,
                    cx,
                ));
            rows.push(actions.into_any_element());
        }
        self.section_card(
            theme,
            "Diagnostic Export",
            SettingsSection::DiagnosticExport,
            focus,
            window,
            cx,
            rows,
        )
    }

    fn redact_row(
        &mut self,
        theme: &Theme,
        enabled: bool,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let checked = self.diagnostics_vm.redact_paths();
        let label = "Redact home directory paths";
        let help =
            "Replaces your home directory in profile configs, settings and logs before bundling.";
        let face = div()
            .flex()
            .items_center()
            .gap(theme.spacing(8.0))
            .child(
                div()
                    .text_color(theme.color(ColorToken::AccentStrong))
                    .child(if checked { "☑" } else { "☐" }),
            )
            .child(label);
        let view = cx.weak_entity();
        let control = Focusable::new(
            FocusId::from(REDACT_ID),
            Zone::Content,
            A11y::new(Role::Checkbox, label)
                .checked(checked)
                .description(help.to_owned()),
            face,
        )
        .disabled(!enabled)
        .on_activate(move |_, cx| {
            view.update(cx, |view, cx| {
                view.diagnostics_send(DiagnosticsIntent::ToggleRedact, cx);
            })
            .ok();
        })
        .build(focus, window, cx);
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .child(control)
            .child(
                styles::text(theme, TextRole::Caption)
                    .apply(div())
                    .child(help),
            )
            .into_any_element()
    }
}

/// Fixed, path-free text for a failed "Open folder".
fn open_folder_error(error: LinkOpenError) -> ToastSpec {
    let body = match error {
        LinkOpenError::PortalUnavailable => {
            "The system file manager handler (xdg-desktop-portal) is not available. Use Copy path instead."
        }
        LinkOpenError::NotAllowed | LinkOpenError::Failed => {
            "The system file manager handler reported an error. Use Copy path instead."
        }
    };
    ToastSpec::error("Could not open the folder").body(body)
}
