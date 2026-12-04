//! The Overview tab (`HeroDetailPanels.tsx` `overview`): the primary Launch call to action,
//! the runtime, active-profile, launch and hook cards, store metadata, and the health and
//! offline-readiness summary.

use crosshook_view_model::hero::{
    display_path, HeroIntent, HeroProfile, HeroTab, Load, StoreMetadata,
};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::icons::Icon;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};

use crate::screens::launch::flow::CommandSummary;

use super::header::{chip, display_name, health_tone, method_id};
use super::{button, kv, muted, safe, section, HeroContext, HeroScreen};

/// Focus ids of the Overview controls.
pub const LAUNCH_CTA_ID: &str = "hero.overview.launch";
pub const RUNTIME_ID: &str = "hero.overview.runtime";
pub const PROFILE_ID: &str = "hero.overview.profile";
pub const LAUNCH_CONFIG_ID: &str = "hero.overview.launch-config";
pub const HOOKS_ID: &str = "hero.overview.hooks";

pub(super) fn build(
    screen: &Entity<HeroScreen>,
    ctx: &HeroContext,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (game, active, profile, health, metadata, optimizations) = {
        let s = screen.read(cx);
        let vm = &s.vm;
        (
            vm.game().unwrap_or_default().to_owned(),
            vm.active_profile().unwrap_or_default().to_owned(),
            vm.profile().cloned().unwrap_or_default(),
            vm.health().cloned().unwrap_or_default(),
            vm.metadata().cloned().unwrap_or_default(),
            super::launch_tab::shown_optimizations(s, cx),
        )
    };
    let tab_button = |id: &'static str, label: &'static str, tab: HeroTab| {
        let screen = screen.clone();
        button(
            theme,
            id,
            label,
            None,
            ButtonVariant::Secondary,
            move |window, cx| {
                screen.update(cx, |s, cx| s.request_tab(tab, window, cx));
            },
        )
    };
    let launch = {
        let screen = screen.clone();
        button(
            theme,
            LAUNCH_CTA_ID,
            format!("Launch {}", display_name(ctx, &game)),
            Some(Icon::Play),
            ButtonVariant::Primary,
            move |_, cx| screen.update(cx, |s, cx| s.send(HeroIntent::Launch, cx)),
        )
    };
    let controls = [
        launch,
        tab_button(RUNTIME_ID, "Open runtime", HeroTab::Profiles),
        tab_button(PROFILE_ID, "Open profile", HeroTab::Profiles),
        tab_button(
            LAUNCH_CONFIG_ID,
            "Edit launch config",
            HeroTab::LaunchOptions,
        ),
        tab_button(HOOKS_ID, "Manage hooks", HeroTab::LaunchOptions),
    ]
    .map(|b| b.build(focus, window, cx));
    let [launch, runtime, open_profile, launch_config, hooks] = controls;

    let p = profile.ready();
    let path = |f: fn(&HeroProfile) -> &str| display_path(p.map(f)).to_owned();
    let mut grid = div()
        .flex()
        .flex_wrap()
        .items_start()
        .gap(theme.spacing(12.0));
    match &profile {
        Load::Loading => grid = grid.child(muted(theme, "Loading profile details…")),
        Load::Failed(error) => grid = grid.child(warn(theme, error.to_string())),
        _ => {}
    }
    grid = grid
        .child(
            action_card(
                theme,
                "Runtime",
                "Jump to the runtime fields in the Profiles editor.",
                runtime,
            )
            .child(kv(theme, "Prefix", path(|p| &p.prefix_path), true))
            .child(kv(theme, "Proton", path(|p| &p.proton_path), true)),
        )
        .child(
            action_card(
                theme,
                "Active profile",
                "Open the selected profile editor for this game.",
                open_profile,
            )
            .child(kv(theme, "Profile", active.clone(), false))
            .child(kv(theme, "Game", display_name(ctx, &game), false)),
        )
        .child(
            action_card(
                theme,
                "Launch command",
                "Open the launch configuration and command preview.",
                launch_config,
            )
            .child(kv(
                theme,
                "Method",
                p.and_then(|p| p.method).map_or("Not available", method_id),
                false,
            ))
            .child({
                let summary = optimizations_summary(optimizations.as_deref());
                let selector = format!("hero.overview.optimizations:{summary}");
                kv(theme, "Optimizations", summary, false).debug_selector(move || selector)
            })
            .child({
                let line = gpui::SharedString::from(command_line(ctx, cx));
                let selector = line.clone();
                kv(theme, "Command", line, true)
                    .debug_selector(move || format!("hero.overview.command:{selector}"))
            }),
        )
        .child(
            action_card(
                theme,
                "Trainer hook",
                "Open the Pre/post hooks surface in Launch options.",
                hooks,
            )
            .child(kv(
                theme,
                "Pre-launch",
                format!("{} configured", p.map_or(0, |p| p.pre_launch_hooks)),
                false,
            ))
            .child(kv(
                theme,
                "Post-exit",
                format!("{} configured", p.map_or(0, |p| p.post_exit_hooks)),
                false,
            )),
        )
        .child(store_section(theme, ctx, &metadata))
        .child(health_section(theme, &active, &health));

    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(16.0))
        .child(div().flex().child(launch))
        .child(grid)
        .into_any_element()
}

/// The launch summary's optimizations line: how many are enabled.
fn optimizations_summary(enabled: Option<&[String]>) -> String {
    match enabled.map(<[String]>::len) {
        None => "Not available".to_owned(),
        Some(0) => "None enabled".to_owned(),
        Some(1) => "1 enabled".to_owned(),
        Some(n) => format!("{n} enabled"),
    }
}

/// The longest command the launch summary shows; the preview modal has the full text.
const MAX_COMMAND: usize = 600;

/// The launch summary's command line: the launch flow's dry-run of the active profile
/// (Classic's `previewLoading ? 'Building preview…' : effective_command ?? error`).
fn command_line(ctx: &HeroContext, cx: &App) -> String {
    command_text(
        ctx.launch
            .as_ref()
            .map(|flow| flow.read(cx).command_summary()),
    )
}

/// The command line's text for `summary` (`None` without a launch host).
pub(super) fn command_text(summary: Option<&CommandSummary>) -> String {
    match summary {
        None | Some(CommandSummary::Unavailable) => "Not available".to_owned(),
        Some(CommandSummary::Loading) => "Building preview…".to_owned(),
        Some(CommandSummary::Ready(command)) => safe(command, MAX_COMMAND),
        Some(CommandSummary::Failed(error)) => (*error).to_owned(),
    }
}

/// An Overview action card: title, description and its button, then key/value lines.
fn action_card(
    theme: &Theme,
    title: &'static str,
    description: &'static str,
    action: AnyElement,
) -> gpui::Div {
    section(theme, title)
        .child(muted(theme, description))
        .child(div().flex().child(action))
}

fn warn(theme: &Theme, text: String) -> gpui::Div {
    styles::text(theme, TextRole::Body)
        .apply(div())
        .text_color(theme.color(crosshook_widgets::theme::ColorToken::Warning))
        .child(text)
}

/// Store metadata (`GameDetailsMetadataSection.tsx`).
fn store_section(theme: &Theme, ctx: &HeroContext, metadata: &Load<StoreMetadata>) -> gpui::Div {
    let app_id = ctx
        .card
        .as_ref()
        .map(|c| c.steam_app_id.trim().to_owned())
        .unwrap_or_default();
    let mut card = section(theme, "Store metadata");
    match metadata {
        Load::Idle => {
            card = card.child(muted(
                theme,
                "No Steam App ID on this profile. Metadata lookup is unavailable.",
            ));
        }
        Load::Loading => card = card.child(muted(theme, "Loading Steam metadata…")),
        Load::Failed(_) => {
            card = card.child(muted(
                theme,
                "Steam metadata is unavailable (offline or not cached).",
            ));
        }
        Load::Ready(meta) if !meta.available => {
            card = card.child(muted(
                theme,
                "Steam metadata is unavailable (offline or not cached).",
            ));
        }
        Load::Ready(meta) => {
            if meta.stale {
                card = card.child(muted(
                    theme,
                    "Showing cached metadata; values may be stale.",
                ));
            }
            card = card.child(kv(theme, "Steam App ID", app_id, true));
            if let Some(name) = &meta.name {
                card = card.child(kv(theme, "Steam title", safe(name, 120), false));
            }
            if !meta.genres.is_empty() {
                card = card.child(
                    div().flex().flex_wrap().gap(theme.spacing(6.0)).children(
                        meta.genres
                            .iter()
                            .map(|g| chip(theme, styles::Tone::Neutral, safe(g, 40))),
                    ),
                );
            }
            if let Some(description) = &meta.description {
                card = card.child(
                    styles::text(theme, TextRole::Body)
                        .apply(div())
                        .child(safe(description, 600)),
                );
            }
        }
    }
    card
}

/// Health and offline readiness (`GameDetailsHealthSection.tsx`).
fn health_section(
    theme: &Theme,
    profile: &str,
    health: &Load<crosshook_view_model::hero::HeroHealth>,
) -> gpui::Div {
    let mut card = section(theme, "Health and offline readiness").child(
        styles::text(theme, TextRole::Eyebrow)
            .apply(div())
            .child("Profile health"),
    );
    let report = health.ready();
    match (health, report) {
        (Load::Loading, None) => card = card.child(muted(theme, "Loading health snapshot…")),
        (_, Some(report)) => {
            card = card
                .child(div().flex().child(chip(
                    theme,
                    health_tone(report.level),
                    report.level.label(),
                )))
                .child(kv(
                    theme,
                    "Launch method",
                    report.launch_method.clone(),
                    false,
                ))
                .child(kv(theme, "Checked", report.checked_at.clone(), false))
                .children(report.issues.iter().map(|issue| {
                    muted(
                        theme,
                        format!("{}: {}", issue.severity, safe(&issue.message, 300)),
                    )
                }));
        }
        _ => card = card.child(muted(theme, format!("No health data for {profile} yet."))),
    }
    card = card.child(
        styles::text(theme, TextRole::Eyebrow)
            .apply(div())
            .child("Offline readiness"),
    );
    match report.and_then(|r| r.offline.as_ref()) {
        Some(offline) => {
            card = card
                .child(kv(theme, "Readiness", offline.label(), false))
                .child(kv(theme, "Checked", offline.checked_at.clone(), false))
                .children(
                    offline
                        .blocking_reasons
                        .iter()
                        .map(|reason| muted(theme, safe(reason, 300))),
                );
        }
        None => {
            card = card.child(muted(
                theme,
                "Offline readiness has not been computed for this profile.",
            ));
        }
    }
    card
}
