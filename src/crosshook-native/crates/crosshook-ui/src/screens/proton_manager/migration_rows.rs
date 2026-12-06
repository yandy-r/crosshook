//! The migration review's rows, notices and small text helpers (split from
//! `migration_review.rs`).

use crosshook_view_model::proton_manager::migration::{
    Confidence, MigrationIntent, MigrationReview, MigrationScan, ReviewNotice, RowOutcome,
    Suggestion,
};
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{div, AnyElement, App, IntoElement as _, ParentElement as _, Styled as _};

use super::controls::{banner, pill};
use super::migration_review::{plural, row_suffix, ManualReview, Ui, MANUAL_REVIEW, SELECT_ALL};

pub(super) fn rows(
    ui: &mut Ui<'_>,
    review: &MigrationReview,
    scan: &MigrationScan,
    manual_review: &ManualReview,
    cx: &mut App,
) -> AnyElement {
    let theme = ui.theme.clone();
    let mut out = div().flex().flex_col().gap(theme.spacing(8.0));
    if scan.suggestions.is_empty() && scan.unmatched.is_empty() {
        return muted(&theme, "No stale Proton paths found.");
    }
    let safe: Vec<(usize, &Suggestion)> = scan
        .suggestions
        .iter()
        .enumerate()
        .filter(|(_, s)| s.is_safe())
        .collect();
    let review_rows: Vec<(usize, &Suggestion)> = scan
        .suggestions
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.is_safe())
        .collect();
    if !safe.is_empty() {
        let all = ui.checkbox(
            SELECT_ALL,
            "Select all safe migration suggestions".into(),
            review.all_safe_selected(),
            review.batch_running(),
            MigrationIntent::ToggleAllSafe,
            cx,
        );
        out = out.child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(all)
                .child(format!("Select All ({})", safe.len())),
        );
        for (index, row) in safe {
            out = out.child(row_view(ui, review, index, row, false, cx));
        }
    }
    if !review_rows.is_empty() {
        // Classic's collapsed-by-default `CollapsibleSection`.
        let group = ui.collapsible(
            MANUAL_REVIEW,
            format!("Needs Manual Review ({})", review_rows.len()),
            manual_review.open,
            manual_review.on_toggle.clone(),
            |ui, cx| {
                let mut body = div().flex().flex_col().gap(theme.spacing(8.0)).child(muted(
                    &theme,
                    "These suggestions involve cross-major or cross-family Proton changes. \
                     Review carefully: your WINE prefix may need recreation.",
                ));
                for (index, row) in review_rows {
                    body = body.child(row_view(ui, review, index, row, true, cx));
                }
                body.into_any_element()
            },
            cx,
        );
        out = out.child(group);
    }
    if !scan.unmatched.is_empty() {
        out = out.child(muted(
            &theme,
            "The following profiles have no Proton installation available. Fix manually.",
        ));
        for unmatched in &scan.unmatched {
            out = out.child(
                div()
                    .flex()
                    .flex_col()
                    .child(format!(
                        "{} · {}",
                        unmatched.profile_name,
                        unmatched.field.label()
                    ))
                    .child(path_line(&theme, &unmatched.stale_path, ColorToken::Danger)),
            );
        }
    }
    out.into_any_element()
}

fn row_view(
    ui: &mut Ui<'_>,
    review: &MigrationReview,
    index: usize,
    row: &Suggestion,
    warnings: bool,
    cx: &mut App,
) -> AnyElement {
    let theme = ui.theme.clone();
    let key = row.key();
    let applying = review.is_applying(&key);
    let select = ui.checkbox(
        &row_suffix(index, "select"),
        format!(
            "Select {} ({}) for migration",
            row.profile_name,
            row.field.label()
        ),
        review.is_selected(&key),
        review.batch_running(),
        MigrationIntent::Toggle(key.clone()),
        cx,
    );
    let apply = ui.button(
        &row_suffix(index, "apply"),
        if applying { "Applying…" } else { "Apply" },
        ButtonVariant::Secondary,
        applying,
        MigrationIntent::ApplyRow(key),
        cx,
    );
    let badge = row.confidence();
    let tone = if badge == Confidence::Upgrade {
        Tone::Success
    } else {
        Tone::Warning
    };
    let mut details = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(row.profile_name.clone()),
                )
                .child(
                    styles::text(&theme, TextRole::Muted)
                        .apply(div())
                        .child(row.field.label()),
                )
                .child(format!("{} → {}", row.old_name, row.new_name))
                .child(pill(&theme, tone, badge.label())),
        )
        .child(path_line(&theme, &row.old_path, ColorToken::Danger))
        .child(path_line(&theme, &row.new_path, ColorToken::Success));
    if warnings && row.crosses_major_version {
        details = details.child(warning(
            &theme,
            "Major version change: your WINE prefix may need recreation",
        ));
    }
    if warnings && row.confidence < 0.75 {
        details = details.child(warning(
            &theme,
            "Different Proton family: verify compatibility before applying",
        ));
    }
    div()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .p(theme.spacing(8.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .bg(theme.color(ColorToken::Surface))
        .child(select)
        .child(details)
        .child(apply)
        .into_any_element()
}

pub(super) fn notice_banner(theme: &Theme, notice: &ReviewNotice, cx: &App) -> AnyElement {
    const ID: &str = "proton-manager.migration.notice";
    match notice {
        ReviewNotice::RowDone {
            profile_name,
            outcome,
        } => match outcome {
            RowOutcome::Applied => banner(
                theme,
                ID,
                Tone::Success,
                format!("{profile_name} updated."),
                Vec::new(),
                cx,
            ),
            RowOutcome::Skipped => banner(
                theme,
                ID,
                Tone::Info,
                format!("{profile_name} already had a valid path."),
                Vec::new(),
                cx,
            ),
            RowOutcome::Failed(reason) => banner(
                theme,
                ID,
                Tone::Danger,
                format!("{profile_name}: {reason}"),
                Vec::new(),
                cx,
            ),
        },
        ReviewNotice::Batch(summary) => {
            let mut text = format!(
                "{} profile{} updated.",
                summary.applied,
                plural(summary.applied)
            );
            if !summary.failed.is_empty() {
                text.push_str(&format!(" {} failed.", summary.failed.len()));
            }
            if summary.skipped > 0 {
                text.push_str(&format!(" {} skipped.", summary.skipped));
            }
            for (profile, reason) in &summary.failed {
                text.push_str(&format!(" {profile}: {reason}."));
            }
            let tone = if summary.failed.is_empty() {
                Tone::Success
            } else {
                Tone::Warning
            };
            banner(theme, ID, tone, text, Vec::new(), cx)
        }
        ReviewNotice::Failed(text) => banner(theme, ID, Tone::Danger, text.clone(), Vec::new(), cx),
    }
}

fn path_line(theme: &Theme, path: &str, color: ColorToken) -> AnyElement {
    styles::text(theme, TextRole::Mono)
        .apply(div())
        .text_size(theme.scaled(12.0))
        .text_color(theme.color(color))
        .child(path.to_owned())
        .into_any_element()
}

fn warning(theme: &Theme, text: &str) -> AnyElement {
    div()
        .text_size(theme.scaled(12.0))
        .text_color(theme.color(ColorToken::Warning))
        .child(format!("⚠ {text}"))
        .into_any_element()
}

pub(super) fn muted(theme: &Theme, text: &str) -> AnyElement {
    styles::text(theme, TextRole::Muted)
        .apply(div())
        .child(text.to_owned())
        .into_any_element()
}
