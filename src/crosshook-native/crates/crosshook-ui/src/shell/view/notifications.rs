//! Startup and app-wide notices on the shell's existing notification host.

use std::sync::atomic::{AtomicBool, Ordering};

use crosshook_view_model::settings::runtime_services::BackgroundProtection;
use crosshook_view_model::settings::SettingsSection;
use crosshook_widgets::overlay::ToastSpec;
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Task,
};

use super::Shell;
use crate::bridge::{app_events, call, Session, StartupJob, StartupNotices, UiEvent};
use crate::platform::renderer::RendererNotice;

static MIGRATION_SHOWN: AtomicBool = AtomicBool::new(false);
static VERSION_SCAN_SHOWN: AtomicBool = AtomicBool::new(false);
static RENDERER_SHOWN: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
pub(super) struct Notifications {
    events: Option<Task<()>>,
    refresh: Option<Task<()>>,
    newer_schema: Option<(u32, u32)>,
    background: Option<BackgroundProtection>,
}

impl Shell {
    pub(crate) fn start_notifications(&mut self, session: &Session, cx: &mut Context<Self>) {
        let source = session.clone();
        self.notifications.events = Some(app_events(
            session,
            cx,
            move |shell: &mut Shell, event, cx| {
                if matches!(
                    event,
                    UiEvent::Resync
                        | UiEvent::BackgroundProtectionChanged
                        | UiEvent::StartupJobFinished(
                            StartupJob::BackgroundPortal | StartupJob::VersionScan
                        )
                ) {
                    shell.refresh_notifications(&source, cx);
                }
            },
        ));
        self.refresh_notifications(session, cx);
    }

    fn refresh_notifications(&mut self, session: &Session, cx: &mut Context<Self>) {
        self.notifications.refresh = Some(call(
            cx,
            session.startup_notices(),
            |shell: &mut Shell, result, cx| match result {
                Ok(notices) => shell.apply_startup_notices(notices, cx),
                Err(error) => tracing::warn!(%error, "could not read startup notices"),
            },
        ));
    }

    fn apply_startup_notices(&mut self, notices: StartupNotices, cx: &mut Context<Self>) {
        self.notifications.newer_schema = notices.newer_schema;
        self.notifications.background = Some(notices.background);
        if let Some(spec) = migration_toast(notices.migration, &MIGRATION_SHOWN) {
            self.overlays.toast(spec, cx);
        }
        if notices.version_mismatches > 0 && claim(&VERSION_SCAN_SHOWN) {
            self.overlays.toast(
                ToastSpec::warning("Game or trainer versions changed").body(format!(
                    "Profiles to review in Health: {}.",
                    notices.version_mismatches
                )),
                cx,
            );
        }
        cx.notify();
    }

    /// The one-time renderer toast (M5-03): why `auto` left the preferred GPU
    /// path, with an action to the renderer setting.
    pub(crate) fn show_renderer_notice(&mut self, notice: RendererNotice, cx: &mut Context<Self>) {
        if !claim(&RENDERER_SHOWN) {
            return;
        }
        let shell = cx.weak_entity();
        self.overlays.toast_with_action(
            ToastSpec::warning(notice.title).body(notice.body),
            "renderer.settings",
            "Renderer settings",
            move |_, _, window, cx| {
                if let Some(shell) = shell.upgrade() {
                    shell.update(cx, |shell, cx| {
                        shell.navigate_to_settings_section(SettingsSection::Appearance, window, cx);
                    });
                }
            },
            cx,
        );
    }

    pub(super) fn metadata_banner(&self, theme: &Theme) -> Option<AnyElement> {
        let (found, supported) = self.notifications.newer_schema?;
        Some(
            div().id("metadata-newer-schema")
                .role(gpui::Role::Alert)
                .p(theme.spacing(8.0))
                .text_color(theme.color(ColorToken::Warning))
                .child(format!(
                    "Library metadata uses schema {found}. This CrossHook supports up to {supported}. History, health and catalogs are read-only until you update. Profile files still save."
                ))
                .into_any_element()
        )
    }

    pub(super) fn background_status(&self, theme: &Theme) -> Option<AnyElement> {
        let state = self.notifications.background?;
        (state != BackgroundProtection::NotApplicable).then(|| {
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .ml_auto()
                .child("Background")
                .child(crate::screens::background_protection::indicator(
                    "shell-background",
                    state,
                    theme,
                ))
                .into_any_element()
        })
    }

    pub(super) fn navigation_failed(&self, message: String, cx: &mut App) {
        self.overlays
            .toast(ToastSpec::error("Could not open Classic").body(message), cx);
    }
}

fn migration_toast(
    migration: Option<crate::bridge::MigrationCounts>,
    shown: &AtomicBool,
) -> Option<ToastSpec> {
    let counts = migration?;
    if counts.config + counts.imported == 0 || !claim(shown) {
        return None;
    }
    Some(
        ToastSpec::success("Imported legacy CrossHook data").body(format!(
        "Configuration files imported: {}. Data folders imported: {}. Data folders skipped: {}.",
        counts.config, counts.imported, counts.skipped
    )),
    )
}

fn claim(shown: &AtomicBool) -> bool {
    !shown.swap(true, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::MigrationCounts;

    #[test]
    fn migration_shows_all_counts_once_and_ignores_empty_reports() {
        let shown = AtomicBool::new(false);
        let counts = |config, imported, skipped| {
            Some(MigrationCounts {
                config,
                imported,
                skipped,
            })
        };
        assert!(migration_toast(None, &shown).is_none());
        assert!(migration_toast(counts(0, 0, 3), &shown).is_none());
        let toast = migration_toast(counts(1, 2, 3), &shown).expect("migration toast");
        assert_eq!(
            toast.body.as_deref(),
            Some("Configuration files imported: 1. Data folders imported: 2. Data folders skipped: 3.")
        );
        assert!(migration_toast(counts(1, 2, 3), &shown).is_none());
    }
}
