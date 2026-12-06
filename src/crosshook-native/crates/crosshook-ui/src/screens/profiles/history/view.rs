//! The reusable history body and its workspace dialog host.

use std::rc::Rc;

use crosshook_view_model::ServiceErrorKind;
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, ModalZone, Role, Zone};
use crosshook_widgets::overlay::{DismissPolicy, ModalSpec, Overlays, ToastSpec};
use crosshook_widgets::r#virtual::{ItemContext, VirtualList};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, px, AccessibleAction, AnyElement, App, Context, Entity,
    InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, WeakEntity, Window,
};

use super::{diff, row, HistoryPanel};
use crate::bridge::profile_history::{DiffMode, Revision};

pub(crate) fn open_dialog(panel: Entity<HistoryPanel>, overlays: &Overlays, cx: &mut App) {
    let content_overlays = overlays.clone();
    let opened = overlays.open_modal(
        ModalSpec::new("Configuration history")
            .width(940.)
            .dismiss(DismissPolicy::DIALOG),
        move |modal, focus, window, cx| {
            let theme = Theme::global(cx).clone();
            let profile = panel.read(cx).profile.clone();
            let body = focus.with_modal_scope(ModalZone::Overlay, modal.layer, |focus| {
                panel.update(cx, |panel, cx| panel.build_body(focus, window, cx))
            });
            let close = modal
                .focusable(
                    "close",
                    A11y::new(Role::Button, "Close"),
                    button_face(&theme, "Close", false, true, ButtonVariant::Secondary),
                )
                .on_activate({
                    let overlays = content_overlays.clone();
                    let id = modal.id;
                    move |_, cx| {
                        overlays.close(id, cx);
                    }
                })
                .build(focus, window, cx);
            div()
                .flex()
                .flex_col()
                .p(theme.spacing(16.))
                .gap(theme.spacing(10.))
                .child(format!(
                    "Configuration history · {}",
                    one_line(&profile, 80)
                ))
                .child(body)
                .child(close)
                .into_any_element()
        },
        cx,
    );
    if opened.is_none() {
        overlays.toast(ToastSpec::error("Close the open dialog first."), cx);
    }
}

impl HistoryPanel {
    /// Builds the timeline and comparison using the caller's focus layer.
    pub(crate) fn build_body(
        &self,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = match &self.revisions {
            None => return notice("Loading revision history…"),
            Some(Err(error)) if error.kind == ServiceErrorKind::Unavailable => {
                const MESSAGE: &str = "Configuration history is unavailable because the metadata store is inaccessible. Profile editing is still available.";
                let line = div()
                    .id("config-history.unavailable")
                    .debug_selector(|| "config-history.unavailable".to_owned())
                    .child(MESSAGE);
                return crosshook_widgets::a11y::Region::Alert
                    .named(line, MESSAGE, cx)
                    .into_any_element();
            }
            Some(Err(_)) => {
                return alert(
                    "config-history.list-error",
                    "Could not load configuration history.",
                    cx,
                );
            }
            Some(Ok(rows)) if rows.is_empty() => {
                return div()
                    .debug_selector(|| "config-history.empty".into())
                    .child("No saved revisions for this profile.")
                    .into_any_element()
            }
            Some(Ok(rows)) => rows.clone(),
        };
        let theme = Theme::global(cx).clone();
        let target = cx.weak_entity();
        let selected = self.selection;
        self.timeline_rows.set_row_height(theme.scaled(58.));
        let selection_target = target.clone();
        let activate = Rc::new(move |id, cx: &mut App| {
            _ = selection_target.update(cx, |panel, cx| panel.select(id, cx));
        });
        let profile = self.profile.clone();
        let timeline = VirtualList::new(
            "config-history.timeline",
            "Revision timeline",
            &self.timeline_rows,
            {
                let rows = rows.clone();
                let theme = theme.clone();
                let activate = activate.clone();
                move |item, _, _cx| {
                    let revision = &rows[item.index];
                    let id = revision.id;
                    let activate = activate.clone();
                    let row = timeline_row(revision, &profile, selected, item, rows.len(), &theme)
                        .on_a11y_action(AccessibleAction::Click, move |_, _, cx| activate(id, cx));
                    #[cfg(any(test, feature = "test-support"))]
                    row::record("config-history.timeline", item, &row, _cx);
                    row.into_any_element()
                }
            },
        )
        .on_activate(move |index, _, cx| {
            if let Some(row) = rows.get(index) {
                activate(row.id, cx);
            }
        })
        .build(focus, window, cx);
        // Keep the comparison readable in a Deck-size overlay while the
        // timeline and diff scroll independently.
        let height = (window.viewport_size().height - theme.scaled(220.))
            .clamp(theme.scaled(125.), theme.scaled(460.));
        div()
            .flex()
            .gap(theme.spacing(12.))
            .child(
                div()
                    .w(theme.scaled(215.))
                    .h(height)
                    .flex_shrink_0()
                    .child(timeline),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h(height)
                    .gap(theme.spacing(6.))
                    .children(self.details(&target, &theme, focus, window, cx)),
            )
            .into_any_element()
    }

    fn details(
        &self,
        target: &WeakEntity<Self>,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let Some(revision) = self.selection else {
            return vec![notice("Select a revision to view its changes.")];
        };
        let comparison = self.comparison().map_or_else(
            || "the current configuration".to_owned(),
            |id| format!("revision #{id}"),
        );
        let copyable = matches!(&self.diff, Some(Ok(diff)) if !diff.unified.text.is_empty());
        let marked = matches!(&self.revisions, Some(Ok(rows)) if rows.iter().any(|row| row.id == revision && row.known_good));
        // Mark and Restore stay enabled while a write runs: their handlers ignore
        // presses until it ends, and disabling them would push focus off the
        // control the user just confirmed from.
        let controls = [
            (
                "unified",
                "Unified",
                self.mode == DiffMode::Unified,
                true,
                ButtonVariant::Secondary,
                unified as HistoryAction,
            ),
            (
                "semantic",
                "Semantic",
                self.mode == DiffMode::Semantic,
                true,
                ButtonVariant::Secondary,
                semantic,
            ),
            (
                "copy",
                "Copy diff",
                false,
                copyable,
                ButtonVariant::Secondary,
                copy,
            ),
            (
                "mark",
                "Mark known-good",
                false,
                !marked,
                ButtonVariant::Secondary,
                HistoryPanel::mark,
            ),
            (
                "restore",
                "Restore…",
                false,
                true,
                ButtonVariant::Danger,
                HistoryPanel::confirm_restore,
            ),
        ]
        .into_iter()
        .map(|(id, label, active, enabled, variant, action)| {
            let target = target.clone();
            Focusable::new(
                format!("config-history.{id}"),
                Zone::Content,
                A11y::new(Role::Button, label),
                button_face(theme, label, active, enabled, variant),
            )
            .disabled(!enabled)
            .aria(move |el| {
                if matches!(id, "unified" | "semantic") {
                    el.aria_toggled(if active {
                        gpui::Toggled::True
                    } else {
                        gpui::Toggled::False
                    })
                } else {
                    el
                }
            })
            .on_activate(move |_, cx| {
                _ = target.update(cx, action);
            })
            .build(focus, window, cx)
        })
        .collect::<Vec<_>>();

        let mut children = vec![
            notice(format!("Revision #{revision} compared with {comparison}")),
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(5.))
                .children(controls)
                .into_any_element(),
        ];
        let data = match &self.diff {
            None => {
                children.push(notice("Loading comparison…"));
                return children;
            }
            Some(Err(_)) => {
                children.push(alert(
                    "config-history.diff-error",
                    "Could not compare this revision.",
                    cx,
                ));
                return children;
            }
            Some(Ok(data)) => data.clone(),
        };
        if data.truncated {
            const MESSAGE: &str = "Diff truncated. Some changes are omitted.";
            let line = div()
                .id("config-history.truncated")
                .debug_selector(|| "config-history.truncated".to_owned())
                .text_color(theme.color(ColorToken::Warning))
                .child(MESSAGE);
            children.push(
                crosshook_widgets::a11y::Region::Alert
                    .named(line, MESSAGE, cx)
                    .into_any_element(),
            );
        }
        if data.semantic_parse_failed {
            children.push(notice(
                "Semantic comparison is unavailable for these snapshots. Showing the unified diff.",
            ));
        }
        let (list, count) = if let Some(fields) = &data.fields {
            let count = fields.len();
            self.semantic_rows.set_count(count);
            let theme = theme.clone();
            let list = VirtualList::new(
                "config-history.diff",
                "Semantic diff",
                &self.semantic_rows,
                move |item, _, _cx| {
                    let field = &data.fields.as_ref().expect("semantic rows")[item.index];
                    let row = diff::semantic_row(field, item, count, &theme);
                    #[cfg(any(test, feature = "test-support"))]
                    row::record("config-history.diff", item, &row, _cx);
                    row.into_any_element()
                },
            );
            (list, count)
        } else {
            let count = self.hunks.count(&data.unified);
            self.diff_rows.set_count(count);
            self.diff_rows.set_row_height(theme.scaled(24.));
            let index = self.hunks.indexer();
            let row_index = self.hunks.indexer();
            let collapsed = self.hunks.collapsed_snapshot();
            let theme = theme.clone();
            let summary = format!("+{} / −{}", data.added, data.removed);
            children.push(notice(summary));
            let rows = data.clone();
            let target = target.clone();
            let toggle = Rc::new(move |visible, cx: &mut App| {
                let header = index(visible);
                if data.unified.hunk_headers.binary_search(&header).is_ok() {
                    _ = target.update(cx, |panel, cx| {
                        if matches!(&panel.diff, Some(Ok(current)) if Rc::ptr_eq(current, &data)) {
                            panel.hunks.toggle(&data.unified, header);
                            cx.notify();
                        }
                    });
                }
            });
            let toggle_row = toggle.clone();
            let list = VirtualList::new(
                "config-history.diff",
                "Unified diff",
                &self.diff_rows,
                move |item, _, _cx| {
                    let line = row_index(item.index);
                    let header = rows.unified.hunk_headers.binary_search(&line).is_ok();
                    let collapsed = collapsed.contains(&line);
                    let row = diff::unified_row(
                        rows.unified.line(line),
                        header,
                        collapsed,
                        item,
                        count,
                        &theme,
                    )
                    .when(header, |row| {
                        let toggle = toggle_row.clone();
                        row.role(gpui::Role::Button)
                            .aria_expanded(!collapsed)
                            .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                                toggle(item.index, cx);
                            })
                    });
                    #[cfg(any(test, feature = "test-support"))]
                    row::record("config-history.diff", item, &row, _cx);
                    row.into_any_element()
                },
            )
            .on_activate(move |visible, _, cx| toggle(visible, cx));
            (list, count)
        };
        children.push(if count == 0 {
            notice("No changes to display.")
        } else {
            div()
                .flex_1()
                .min_h(px(24.))
                .debug_selector(|| "config-history.diff-viewport".to_owned())
                .child(list.build(focus, window, cx))
                .into_any_element()
        });
        children
    }
}

type HistoryAction = fn(&mut HistoryPanel, &mut Context<HistoryPanel>);

fn unified(panel: &mut HistoryPanel, cx: &mut Context<HistoryPanel>) {
    panel.select_mode(DiffMode::Unified, cx);
}

fn semantic(panel: &mut HistoryPanel, cx: &mut Context<HistoryPanel>) {
    panel.select_mode(DiffMode::Semantic, cx);
}

fn copy(panel: &mut HistoryPanel, cx: &mut Context<HistoryPanel>) {
    panel.copy_diff(cx);
}

fn button_face(
    theme: &Theme,
    label: &'static str,
    active: bool,
    enabled: bool,
    variant: ButtonVariant,
) -> gpui::Stateful<gpui::Div> {
    let variant = if active {
        ButtonVariant::Primary
    } else {
        variant
    };
    styles::button(theme, variant, ButtonSize::Compact)
        .apply(div().id("button-face"), enabled)
        .when(!enabled, |el| el.opacity(0.5))
        .child(label)
}

fn notice(text: impl Into<gpui::SharedString>) -> AnyElement {
    div().child(text.into()).into_any_element()
}

fn alert(id: &'static str, text: &'static str, cx: &App) -> AnyElement {
    let line = div().id(id).child(text);
    crosshook_widgets::a11y::Region::Alert
        .named(line, text, cx)
        .into_any_element()
}

fn timeline_row(
    revision: &Revision,
    profile: &str,
    selected: Option<i64>,
    item: ItemContext,
    count: usize,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let source = match revision.source.as_str() {
        "manual_save" => "Manual save",
        "rollback_apply" => "Restore",
        "import" => "Import",
        "launch_optimization_save" => "Optimization save",
        "launch_command_arguments_save" => "Command arguments save",
        "preset_apply" => "Preset applied",
        "migration" => "Migration",
        _ => "Profile save",
    };
    let lineage = revision
        .restored_from
        .map_or_else(String::new, |id| format!(" · from #{id}"));
    let marker = if revision.known_good {
        " · Known-good"
    } else {
        ""
    };
    let active = selected == Some(revision.id);
    let title = format!("#{}{marker} · {source}{lineage}", revision.id);
    let date = one_line(&revision.created_at, 40);
    let renamed = (revision.profile_name_at_write != profile)
        .then(|| format!("Was {}", one_line(&revision.profile_name_at_write, 65)));
    let label = format!(
        "{title}. {date}. {}",
        renamed.as_deref().unwrap_or_default()
    );
    row::list_item(
        gpui::ElementId::NamedInteger("config-history.revision".into(), revision.id as u64),
        item,
        count,
        label,
    )
    .aria_selected(active)
    .flex()
    .flex_col()
    .px(theme.spacing(5.))
    .when(active, |el| el.bg(theme.color(ColorToken::AccentSoft)))
    .child(div().truncate().child(title))
    .child(
        div()
            .truncate()
            .text_color(theme.color(ColorToken::TextMuted))
            .child(date),
    )
    .when_some(renamed, |row, name| {
        row.child(
            div()
                .truncate()
                .text_color(theme.color(ColorToken::TextMuted))
                .child(name),
        )
    })
}
