//! Banners (catalog freshness, read-only roots, refused installs and cancels, load errors) and
//! the install progress cards (Classic `InstallProgressBar.tsx`).
//!
//! Every text is fixed or the service's own path-free message.

use crosshook_view_model::proton_manager::{
    ActiveInstall, Banner, InstallPhase, InstallProgress, LoadState, ProtonManagerIntent,
};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, relative, AnyElement, App, Entity, IntoElement as _, ParentElement as _, Styled as _,
    Window,
};

use super::controls::{banner, button, muted};
use super::ProtonManagerScreen;

/// Focus id of the stale banner's Refresh button.
pub const REFRESH_ID: &str = "proton-manager.refresh";
/// Focus id of the load-error banner's Retry button.
pub const RETRY_ID: &str = "proton-manager.retry";
/// Shown when cancel finds no install of this window to stop.
pub const NOTHING_TO_CANCEL: &str =
    "Nothing to cancel: the install already finished or was not started here.";

/// Focus id of a progress card's Cancel or Dismiss button.
pub fn op_button_id(op_id: &str, action: &str) -> String {
    format!("proton-manager.op.{op_id}.{action}")
}

pub(super) fn build(
    screen: &Entity<ProtonManagerScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let (loading, offline, stale, roots_listed, writable_root, root_read_only, banners, cards) = {
        let vm = &screen.read(cx).vm;
        (
            vm.load_state() == LoadState::Loading,
            vm.offline(),
            vm.catalog_stale(),
            !vm.roots().is_empty(),
            vm.has_writable_root(),
            vm.effective_root().is_some_and(|root| !root.writable),
            vm.banners().to_vec(),
            vm.active_installs().to_vec(),
        )
    };
    let mut out = Vec::new();
    if loading {
        out.push(muted(theme, "Loading Proton manager…"));
        return out;
    }
    if offline {
        out.push(banner(
            theme,
            "proton-manager.offline",
            Tone::Warning,
            "Offline: showing the cached catalog. Installs are disabled until the catalog can \
             be refreshed.",
            Vec::new(),
            cx,
        ));
    } else if stale {
        let target = screen.clone();
        let refresh = button(theme, REFRESH_ID, "Refresh", ButtonVariant::Ghost, false)
            .on_activate(move |_, cx| {
                target.update(cx, |s, cx| s.send(ProtonManagerIntent::RefreshCatalog, cx));
            })
            .build(focus, window, cx);
        out.push(banner(
            theme,
            "proton-manager.stale",
            Tone::Info,
            "Catalog data may be stale.",
            vec![refresh],
            cx,
        ));
    }
    if roots_listed && !writable_root {
        out.push(banner(
            theme,
            "proton-manager.no-writable-root",
            Tone::Danger,
            "No writable compatibilitytools.d found. In Flatpak, this typically means the Steam \
             data path is read-only. Install actions are disabled.",
            Vec::new(),
            cx,
        ));
    } else if root_read_only {
        out.push(banner(
            theme,
            "proton-manager.read-only-root",
            Tone::Danger,
            "The selected install root is read-only. Choose a writable root to install versions.",
            Vec::new(),
            cx,
        ));
    }
    for (index, shown) in banners.iter().enumerate() {
        let id = ("proton-manager.notice", index);
        out.push(match shown {
            Banner::InstallFailed(text) => banner(
                theme,
                id,
                Tone::Danger,
                format!("Install failed: {text}"),
                Vec::new(),
                cx,
            ),
            Banner::InstallOffline(text) => banner(
                theme,
                id,
                Tone::Warning,
                format!("Install unavailable: {text}"),
                Vec::new(),
                cx,
            ),
            Banner::CancelFailed(text) => banner(
                theme,
                id,
                Tone::Danger,
                format!("Cancel failed: {text}"),
                Vec::new(),
                cx,
            ),
            Banner::NothingToCancel => {
                banner(theme, id, Tone::Info, NOTHING_TO_CANCEL, Vec::new(), cx)
            }
            Banner::UninstallFailed(text) => banner(
                theme,
                id,
                Tone::Danger,
                format!("Uninstall failed: {text}"),
                Vec::new(),
                cx,
            ),
            Banner::Uninstalled { name, conflicting } if conflicting.is_empty() => banner(
                theme,
                id,
                Tone::Success,
                format!("{name} was uninstalled."),
                Vec::new(),
                cx,
            ),
            Banner::Uninstalled { name, conflicting } => banner(
                theme,
                id,
                Tone::Warning,
                format!(
                    "{name} was uninstalled. The following Steam app IDs referenced it: {}",
                    conflicting.join(", ")
                ),
                Vec::new(),
                cx,
            ),
            Banner::LoadFailed(text) => {
                let target = screen.clone();
                let retry = button(theme, RETRY_ID, "Retry", ButtonVariant::Secondary, false)
                    .on_activate(move |_, cx| {
                        target.update(cx, |s, cx| s.send(ProtonManagerIntent::Reload, cx));
                    })
                    .build(focus, window, cx);
                banner(theme, id, Tone::Danger, text.clone(), vec![retry], cx)
            }
        });
    }
    for card in &cards {
        out.push(progress_card(screen, theme, card, focus, window, cx));
    }
    out
}

fn progress_card(
    screen: &Entity<ProtonManagerScreen>,
    theme: &Theme,
    card: &ActiveInstall,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let phase = card.phase();
    let terminal = phase.is_terminal();
    let percent = card.progress.as_ref().and_then(InstallProgress::percent);
    let fill = percent.map_or(if terminal { 100 } else { 0 }, u32::from);
    let label = card
        .progress
        .as_ref()
        .and_then(|p| p.message.clone())
        .unwrap_or_else(|| format!("Installing {}…", card.key.version));
    let phase_label = card
        .progress
        .as_ref()
        .map_or_else(|| "Resolving…".to_owned(), InstallProgress::phase_label);
    let target = screen.clone();
    let op_id = card.op_id.clone();
    let action = if terminal {
        button(
            theme,
            op_button_id(&card.op_id, "dismiss"),
            "Dismiss",
            ButtonVariant::Ghost,
            false,
        )
        .on_activate(move |_, cx| {
            let op_id = op_id.clone();
            target.update(cx, |s, cx| s.send(ProtonManagerIntent::Dismiss(op_id), cx));
        })
    } else {
        button(
            theme,
            op_button_id(&card.op_id, "cancel"),
            if card.cancel_pending {
                "Cancelling…"
            } else {
                "Cancel"
            },
            ButtonVariant::Ghost,
            card.cancel_pending,
        )
        .on_activate(move |_, cx| {
            let op_id = op_id.clone();
            target.update(cx, |s, cx| s.send(ProtonManagerIntent::Cancel(op_id), cx));
        })
    }
    .build(focus, window, cx);
    let fill_color = match phase {
        InstallPhase::Done => ColorToken::Success,
        InstallPhase::Failed => ColorToken::Danger,
        InstallPhase::Cancelled => ColorToken::TextMuted,
        _ => ColorToken::Accent,
    };
    styles::surface(theme, styles::SurfaceKind::Inset)
        .apply(div())
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .p(theme.spacing(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(
                    styles::text(theme, TextRole::Body)
                        .apply(div())
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(label),
                )
                .child(
                    styles::text(theme, TextRole::Muted)
                        .apply(div())
                        .child(phase_label),
                )
                .child(action),
        )
        .child(
            div()
                .h(theme.scaled(6.0))
                .w_full()
                .rounded(theme.length(LengthToken::RadiusMd))
                .bg(theme.color(ColorToken::BorderMuted))
                .child(
                    div()
                        .h_full()
                        .rounded(theme.length(LengthToken::RadiusMd))
                        .w(relative(fill as f32 / 100.0))
                        .bg(theme.color(fill_color)),
                ),
        )
        .into_any_element()
}
