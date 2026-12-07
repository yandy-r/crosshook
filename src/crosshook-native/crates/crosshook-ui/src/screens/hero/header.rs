//! The Hero Detail header (`HeroDetailHeader.tsx`): Back and the quick actions (Launch,
//! Favorite, Mark Known-Good, Edit profile), the portrait cover, the title, and the status chips (health,
//! Currently Playing, Steam app, network, launch method).
//!
//! No wide hero backdrop or blur: the backdrop substitutes and the dominant-colour tint are
//! M1-46 / YAN-857.

use crosshook_view_model::hero::{HealthLevel, HeroIntent, HeroTab, Load};
use crosshook_view_model::profile::editor::ArtKind;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::icons::Icon;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, img, AnyElement, App, Entity, ImageSource, InteractiveElement as _, IntoElement as _,
    ObjectFit, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Window,
};

use super::{button, HeroContext, HeroEvent, HeroScreen};
use crate::media::{cover_placeholder, CoverKey, CoverState, TextureSize};

/// Focus ids of the header controls.
pub const BACK_ID: &str = "hero.back";
pub const LAUNCH_ID: &str = "hero.launch";
pub const FAVORITE_ID: &str = "hero.favorite";
/// Focus id of the Mark Known-Good quick action.
pub const KNOWN_GOOD_ID: &str = "hero.known-good";
pub const EDIT_ID: &str = "hero.edit";

/// Portrait cover size, in logical pixels (2:3, Classic `.crosshook-hero-detail__portrait`).
const PORTRAIT: (f32, f32) = (120.0, 180.0);

/// A status chip.
pub(super) fn chip(theme: &Theme, tone: Tone, text: impl Into<SharedString>) -> gpui::Div {
    styles::tone(theme, tone)
        .apply(div())
        .px(theme.spacing(10.0))
        .py(theme.spacing(3.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .border(theme.scaled(1.0))
        .text_size(theme.scaled(12.0))
        .child(text.into())
}

/// The chip tone of a health level.
pub(super) fn health_tone(level: HealthLevel) -> Tone {
    match level {
        HealthLevel::Healthy => Tone::Success,
        HealthLevel::Stale => Tone::Warning,
        HealthLevel::Broken => Tone::Danger,
    }
}

/// The game's display name: the card's game name, else the profile name.
pub(super) fn display_name(ctx: &HeroContext, game: &str) -> String {
    let name = ctx
        .card
        .as_ref()
        .map(|card| card.game_name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or(game);
    super::safe(name, 120)
}

pub(super) fn build(
    screen: &Entity<HeroScreen>,
    ctx: &HeroContext,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (game, active, method, custom_portrait, health, covers) = {
        let s = screen.read(cx);
        let vm = &s.vm;
        let profile = vm.profile();
        (
            vm.game().unwrap_or_default().to_owned(),
            vm.active_profile().unwrap_or_default().to_owned(),
            match profile {
                Some(Load::Loading) => Some("Loading…".to_owned()),
                Some(Load::Ready(p)) => p.method.map(|m| method_id(m).to_owned()),
                _ => None,
            },
            match profile {
                Some(Load::Ready(p)) => p.custom_portrait_art_path.clone(),
                _ => String::new(),
            },
            vm.health().and_then(Load::ready).map(|h| h.level),
            s.covers.clone(),
        )
    };
    let name = display_name(ctx, &game);
    let app_id = ctx
        .card
        .as_ref()
        .map(|c| c.steam_app_id.trim().to_owned())
        .unwrap_or_default();
    let favorite = ctx.card.as_ref().is_some_and(|c| c.is_favorite);

    // Quick actions, in Classic order.
    let back = {
        let screen = screen.clone();
        button(
            theme,
            BACK_ID,
            "Back",
            Some(Icon::ArrowLeft),
            ButtonVariant::Ghost,
            move |_, cx| {
                screen.update(cx, super::HeroScreen::request_back);
            },
        )
    };
    let launch = {
        let launch_screen = screen.clone();
        button(
            theme,
            LAUNCH_ID,
            "Launch",
            Some(Icon::Play),
            ButtonVariant::Primary,
            move |_, cx| {
                launch_screen.update(cx, |s, cx| s.send(HeroIntent::Launch, cx));
            },
        )
        .disabled(screen.read(cx).history_writing(cx))
    };
    let favorite_button = {
        let screen = screen.clone();
        let game = game.clone();
        button(
            theme,
            FAVORITE_ID,
            if favorite { "Unfavorite" } else { "Favorite" },
            Some(if favorite {
                Icon::HeartFilled
            } else {
                Icon::Heart
            }),
            ButtonVariant::Secondary,
            move |_, cx| {
                let game = game.clone();
                screen.update(cx, |_, cx| cx.emit(HeroEvent::ToggleFavorite(game)));
            },
        )
        .disabled(!ctx.favorites_available || ctx.card.is_none())
        .aria(move |el| {
            el.aria_toggled(if favorite {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
        })
    };
    let known_good = screen.read(cx).has_known_good().then(|| {
        let s = screen.read(cx);
        let reason = s.known_good_reason(cx);
        let (label, busy) = s.known_good_state(cx);
        let screen = screen.clone();
        let mut control = button(
            theme,
            KNOWN_GOOD_ID,
            label,
            Some(Icon::Check),
            ButtonVariant::Secondary,
            move |_, cx| {
                screen.update(cx, super::HeroScreen::mark_known_good);
            },
        )
        .disabled(reason.is_some() || busy);
        if let Some(reason) = reason {
            control = control.description(reason.into());
        }
        control
    });
    let edit = {
        let screen = screen.clone();
        button(
            theme,
            EDIT_ID,
            "Edit profile",
            Some(Icon::Pencil),
            ButtonVariant::Secondary,
            move |window, cx| {
                screen.update(cx, |s, cx| s.request_tab(HeroTab::Profiles, window, cx));
            },
        )
    };
    let back = back.build(focus, window, cx);
    let actions: Vec<_> = [Some(launch), Some(favorite_button), known_good, Some(edit)]
        .into_iter()
        .flatten()
        .map(|b| b.build(focus, window, cx))
        .collect();

    let top = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(theme.spacing(8.0))
        .child(back)
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(8.0))
                .children(actions),
        );

    let size = TextureSize::from_layout(
        f32::from(theme.scaled(PORTRAIT.0)),
        f32::from(theme.scaled(PORTRAIT.1)),
        window.scale_factor(),
    );
    let cover =
        CoverKey::for_art(&app_id, Some(&custom_portrait), ArtKind::Portrait, size).map(|key| {
            covers.update(cx, |c, cx| {
                c.want([key.clone()], cx);
                c.state(&key)
            })
        });
    let portrait = portrait(theme, cover, &name, cx);

    let mut chips = Vec::new();
    if let Some(level) = health {
        chips.push(chip(
            theme,
            health_tone(level),
            format!("Health: {}", level.label()),
        ));
    }
    if ctx.running {
        chips.push(chip(theme, Tone::Accent, "Currently Playing"));
    }
    let app_label = if app_id.is_empty() {
        "Not set"
    } else {
        app_id.as_str()
    };
    chips.push(chip(theme, Tone::Neutral, format!("Steam app {app_label}")));
    chips.push(chip(
        theme,
        Tone::Neutral,
        format!("Favorite: {}", if favorite { "Yes" } else { "No" }),
    ));
    let network = screen
        .read(cx)
        .vm
        .profile()
        .and_then(Load::ready)
        .map(|p| p.network_isolation);
    chips.push(chip(
        theme,
        Tone::Neutral,
        format!(
            "Network: {}",
            if network == Some(true) {
                "Isolated"
            } else {
                "Default"
            }
        ),
    ));
    chips.push(chip(
        theme,
        Tone::Neutral,
        format!("Launch method: {}", method.as_deref().unwrap_or("—")),
    ));

    let brief = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .flex_1()
        .min_w(theme.scaled(240.0))
        .child(
            styles::text(theme, TextRole::Eyebrow)
                .apply(div())
                .child("Library"),
        )
        .child(
            styles::text(theme, TextRole::Title)
                .apply(div())
                .id("hero.heading")
                .role(gpui::accesskit::Role::Heading)
                .aria_level(1)
                .aria_label(name.clone())
                .child(name),
        )
        .child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(format!("Profile {active}")),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(6.0))
                .children(chips),
        );

    div()
        .debug_selector(|| "hero.header".into())
        .flex_none()
        .flex()
        .flex_col()
        .gap(theme.spacing(16.0))
        .child(top)
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(20.0))
                .child(portrait)
                .child(brief),
        )
        .into_any_element()
}

/// The resolved method id Classic shows (`resolveLaunchMethod`).
pub(super) fn method_id(method: crosshook_view_model::launch::LaunchMethod) -> &'static str {
    use crosshook_view_model::launch::LaunchMethod as M;
    match method {
        M::ProtonRun => "proton_run",
        M::SteamApplaunch => "steam_applaunch",
        M::Native => "native",
    }
}

/// The portrait: the cover, a loading surface, or the initials (decorative).
fn portrait(theme: &Theme, cover: Option<CoverState>, name: &str, cx: &App) -> AnyElement {
    let frame = div()
        .debug_selector(|| "hero.portrait".into())
        .flex_none()
        .w(theme.scaled(PORTRAIT.0))
        .h(theme.scaled(PORTRAIT.1))
        .rounded(theme.length(LengthToken::RadiusMd))
        .overflow_hidden()
        .bg(theme.color(ColorToken::Surface1));
    match cover {
        Some(CoverState::Ready(cover)) => frame
            .child(
                img(ImageSource::Render(cover.image.clone()))
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
            .into_any_element(),
        Some(CoverState::Loading) => frame
            .child(cover_placeholder("hero.portrait.loading", theme, cx))
            .into_any_element(),
        Some(CoverState::Missing) | None => frame
            .flex()
            .items_center()
            .justify_center()
            .text_color(theme.color(ColorToken::TextMuted))
            .text_size(theme.scaled(32.0))
            .font_weight(gpui::FontWeight::BOLD)
            .child(name.chars().take(2).collect::<String>().to_uppercase())
            .into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use gpui::{px, AppContext as _, Context, IntoElement, Render, TestAppContext};

    use super::*;
    use crosshook_widgets::theme::ThemeOptions;

    struct Portrait {
        reduced_motion: bool,
        clipped: bool,
        loading: bool,
    }

    impl Render for Portrait {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let theme = Theme::new(ThemeOptions {
                reduced_motion: self.reduced_motion,
                ..ThemeOptions::default()
            });
            let cover = if self.loading {
                CoverState::Loading
            } else {
                CoverState::Missing
            };
            div().relative().size(px(240.)).overflow_hidden().child(
                div()
                    .absolute()
                    .top(px(if self.clipped { -180. } else { 0. }))
                    .child(portrait(&theme, Some(cover), "Game", cx)),
            )
        }
    }

    #[gpui::test]
    fn portrait_requests_frames_only_while_visible_loading_and_motion_is_allowed(
        cx: &mut TestAppContext,
    ) {
        let window = cx.add_window(|_, _| Portrait {
            reduced_motion: false,
            clipped: false,
            loading: true,
        });

        // Full motion, theme reduced, GPUI reduced, clipped, and missing art.
        for (reduced_motion, reduce_gpui, clipped, loading, animates) in [
            (false, false, false, true, true),
            (true, false, false, true, false),
            (false, true, false, true, false),
            (false, false, true, true, false),
            (false, false, false, false, false),
        ] {
            window
                .update(cx, |view, _, cx| {
                    view.reduced_motion = reduced_motion;
                    view.clipped = clipped;
                    view.loading = loading;
                    cx.set_reduce_motion(reduce_gpui);
                    cx.notify();
                })
                .unwrap();
            let frames = cx
                .update_window(window.into(), |_, window, cx| {
                    window.simulate_next_frame(cx);
                    window.refresh();
                    let _ = window.draw(cx);
                    window.simulate_next_frame(cx)
                })
                .unwrap();
            assert_eq!(
                frames > 0,
                animates,
                "theme reduced={reduced_motion}, gpui reduced={reduce_gpui}, clipped={clipped}, loading={loading}",
            );
        }
    }
}
