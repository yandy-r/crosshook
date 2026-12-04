use std::path::{Path, PathBuf};

use crate::bridge::hero_mods::ProfileModRecord;
use crate::bridge::hero_mods::ValidationSeverity;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::{ConfirmSpec, ToastSpec};
use crosshook_widgets::theme::styles::ButtonVariant;
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};

use crate::platform::clipboard::{Clipboard as _, SystemClipboard};
use crate::screens::hero::{button, muted, safe, section};

use super::{category_label, form, record_input, ModWrite, ModsPanel};

pub(in crate::screens::hero) fn build(
    panel: &Entity<ModsPanel>,
    executable: &str,
    has_trainer: bool,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let mut section = section(&theme, "Installed mods");
    let state = panel.read(cx);
    let snapshot = match state.snapshot.as_ref() {
        Some(Ok(snapshot)) if snapshot.registry.available => snapshot,
        Some(Ok(_)) => {
            return section
                .child(muted(
                    &theme,
                    "Mod registry is unavailable. Coexistence advisories are hidden.",
                ))
                .into_any_element()
        }
        Some(Err(error)) => {
            let message = safe(&error.message, 300);
            let reload = panel.downgrade();
            let retry = button(
                &theme,
                "hero.mods.retry",
                "Retry",
                None,
                ButtonVariant::Secondary,
                move |_, cx| {
                    reload.update(cx, ModsPanel::reload).ok();
                },
            )
            .build(focus, window, cx);
            return section
                .child(muted(&theme, message))
                .child(retry)
                .into_any_element();
        }
        None => {
            return section
                .child(muted(&theme, "Loading mod registry…"))
                .into_any_element()
        }
    };

    if has_trainer && snapshot.registry.mods.iter().any(|entry| entry.enabled) {
        section = match &snapshot.advisories {
            Ok(issues) if issues.is_empty() => section.child(muted(
                &theme,
                "No coexistence conflicts detected for the current trainer loading mode.",
            )),
            Ok(issues) => section.children(issues.iter().map(|issue| {
                let severity = match issue.severity {
                    ValidationSeverity::Fatal => "Error",
                    ValidationSeverity::Warning => "Warning",
                    ValidationSeverity::Info => "Info",
                };
                let code = issue.code.clone().unwrap_or_default();
                div()
                    .debug_selector(move || format!("hero.mods.advisory.{code}"))
                    .child(format!("{severity} · {}", safe(&issue.message, 400)))
                    .child(muted(&theme, safe(&issue.help, 600)))
            })),
            Err(_) => section.child(muted(&theme, "Coexistence advisories are unavailable.")),
        };
    }

    let enabled = state.ready();
    let scanning = state.scan.is_some();
    let writing = state.writing.is_some();
    let form = state.form.clone();
    let errors = state.errors.clone();
    let can_change_row = enabled && form.is_none();
    let mut entries = snapshot.registry.mods.clone();
    entries.sort_by_key(|entry| {
        (
            !entry.enabled,
            entry.category as usize,
            entry.name.to_lowercase(),
        )
    });

    let form_panel = panel.downgrade();
    let add = button(
        &theme,
        "hero.mods.add",
        "Add mod",
        None,
        ButtonVariant::Primary,
        move |window, cx| {
            form_panel
                .update(cx, |panel, cx| {
                    if panel.ready() {
                        panel.form = Some(form::ModForm::new(None, window, cx));
                        panel.errors.clear();
                        cx.notify();
                    }
                })
                .ok();
        },
    )
    .disabled(!enabled || form.is_some())
    .build(focus, window, cx);
    let scan_panel = panel.downgrade();
    let scan = button(
        &theme,
        "hero.mods.detect",
        if scanning {
            "Scanning…"
        } else {
            "Scan game directory"
        },
        None,
        ButtonVariant::Secondary,
        move |_, cx| {
            scan_panel.update(cx, ModsPanel::detect).ok();
        },
    )
    .disabled(game_directory(executable).is_none() || form.is_some())
    .build(focus, window, cx);
    section = section.child(
        div()
            .flex()
            .flex_wrap()
            .gap(theme.spacing(8.0))
            .child(add)
            .child(scan),
    );
    if game_directory(executable).is_none() {
        section = section.child(muted(
            &theme,
            "Set the game executable path to enable detection.",
        ));
    }
    if writing {
        section = section.child(muted(&theme, "Saving mod registry…"));
    }
    section = section.children(errors.iter().map(|error| muted(&theme, safe(error, 300))));
    if let Some(form) = form {
        section = section.child(form::build(panel, form, enabled, focus, window, cx));
    }
    if entries.is_empty() {
        section = section.child(muted(&theme, "No mods registered for this game yet."));
    }
    for entry in entries {
        section = section.child(row(
            panel,
            entry,
            executable,
            can_change_row,
            focus,
            window,
            cx,
        ));
    }
    section.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn row(
    panel: &Entity<ModsPanel>,
    entry: ProfileModRecord,
    executable: &str,
    enabled: bool,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Div {
    let theme = Theme::global(cx).clone();
    let id = format!("hero.mods.{}", entry.mod_id);
    let shown_name = safe(&entry.name, 160);
    let mut content = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .child(format!(
            "{} · {} · {}",
            shown_name,
            category_label(entry.category),
            entry.provenance.as_str()
        ));
    let mut actions = div().flex().flex_wrap().gap(theme.spacing(8.0));
    let editor = panel.downgrade();
    let selected = entry.clone();
    let edit = button(
        &theme,
        format!("{id}.edit"),
        "Edit",
        None,
        ButtonVariant::Secondary,
        move |window, cx| {
            editor
                .update(cx, |panel, cx| {
                    if panel.ready() {
                        panel.form = Some(form::ModForm::new(Some(&selected), window, cx));
                        panel.errors.clear();
                        cx.notify();
                    }
                })
                .ok();
        },
    )
    .disabled(!enabled)
    .build(focus, window, cx);
    let switch = panel.downgrade();
    let record = entry.clone();
    let toggle = button(
        &theme,
        format!("{id}.toggle"),
        if entry.enabled { "Disable" } else { "Enable" },
        None,
        ButtonVariant::Secondary,
        move |_, cx| {
            switch
                .update(cx, |panel, cx| {
                    let mut input = record_input(&record);
                    input.enabled = !input.enabled;
                    panel.write(ModWrite::Save(Some(record.mod_id.clone()), input), cx);
                })
                .ok();
        },
    )
    .disabled(!enabled)
    .build(focus, window, cx);
    let remove = panel.downgrade();
    let mod_id = entry.mod_id.clone();
    let confirm = button(
        &theme,
        format!("{id}.remove"),
        "Remove",
        None,
        ButtonVariant::Danger,
        move |_, cx| {
            remove
                .update(cx, |panel, cx| {
                    panel.confirm_remove(&shown_name, mod_id.clone(), cx);
                })
                .ok();
        },
    )
    .disabled(!enabled)
    .build(focus, window, cx);
    actions = actions.child(toggle).child(edit).child(confirm);
    if let Some(source) = entry.source_url {
        let shown = safe(&source, 240);
        let copy = button(
            &theme,
            format!("{id}.copy-source"),
            "Copy source URL",
            None,
            ButtonVariant::Secondary,
            move |_, cx| SystemClipboard.write_text(&source, cx),
        )
        .build(focus, window, cx);
        content = content.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(muted(&theme, shown))
                .child(copy),
        );
    }
    for (index, raw) in entry.paths.into_iter().enumerate() {
        let path = resolve_mod_path(executable, &raw);
        let copy = path
            .as_ref()
            .map_or_else(|| raw.clone(), |p| p.to_string_lossy().into_owned());
        let clipboard = button(
            &theme,
            format!("{id}.copy.{index}"),
            "Copy path",
            None,
            ButtonVariant::Secondary,
            move |_, cx| SystemClipboard.write_text(&copy, cx),
        )
        .build(focus, window, cx);
        let open_panel = panel.downgrade();
        let folder = button(
            &theme,
            format!("{id}.folder.{index}"),
            "Open mod folder",
            None,
            ButtonVariant::Secondary,
            {
                let path = path.clone();
                move |_, cx| {
                    if let Some(path) = &path {
                        open_panel
                            .update(cx, |panel, cx| panel.open_folder(path.clone(), cx))
                            .ok();
                    }
                }
            },
        )
        .disabled(path.is_none())
        .build(focus, window, cx);
        content = content.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(muted(&theme, safe(&raw, 300)))
                .child(clipboard)
                .child(folder),
        );
    }
    // Register the row actions and render them in the same order.
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .child(actions)
        .child(content)
}

fn game_directory(executable: &str) -> Option<&Path> {
    let path = Path::new(executable.trim());
    path.is_absolute().then(|| path.parent()).flatten()
}

fn resolve_mod_path(executable: &str, raw: &str) -> Option<PathBuf> {
    let path = Path::new(raw);
    if path.is_absolute() {
        Some(path.to_owned())
    } else {
        Some(game_directory(executable)?.join(path))
    }
}

impl ModsPanel {
    fn confirm_remove(&mut self, name: &str, id: String, cx: &mut gpui::Context<Self>) {
        let Some(overlays) = &self.overlays else {
            return;
        };
        let generation = self.generation;
        let confirmation = overlays.confirm(
            ConfirmSpec::destructive(
                &format!("Remove {name}?"),
                "The mod files will stay on disk.",
                "Remove mod",
            ),
            cx,
        );
        crate::bridge::call(cx, confirmation, move |panel, confirmed, cx| {
            if confirmed && panel.generation == generation {
                panel.write(ModWrite::Remove(id), cx);
            }
        })
        .detach();
    }

    fn open_folder(&mut self, path: PathBuf, cx: &mut gpui::Context<Self>) {
        let open = self.port.open_folder(path, cx);
        crate::bridge::call(cx, open, |panel, result, cx| {
            if result.is_err() {
                if let Some(overlays) = &panel.overlays {
                    overlays.toast(ToastSpec::error("Could not open the mod folder"), cx);
                }
            }
        })
        .detach();
    }
}
