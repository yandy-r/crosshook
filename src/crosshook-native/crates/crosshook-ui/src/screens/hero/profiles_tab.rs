//! The Profiles tab (`HeroDetailProfilesTab.tsx`, `HeroProfileCardList.tsx`): the game's
//! profile cards with the active-profile selector, and the slot the embedded profile editor
//! mounts into (M2-05, which owns autosave).

use crosshook_view_model::hero::HeroIntent;
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::theme::styles::{self, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::header::chip;
use super::{muted, section, HeroContext, HeroScreen};
use crate::screens::profiles::workspace::ProfileWorkspaceView;

/// Focus id of profile card `index`.
pub fn card_focus_id(index: usize) -> FocusId {
    FocusId::from(format!("hero.profile.{index}"))
}

pub(super) fn build(
    screen: &Entity<HeroScreen>,
    ctx: &HeroContext,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let active = screen
        .read(cx)
        .vm
        .active_profile()
        .unwrap_or_default()
        .to_owned();
    let mut list = div().flex().flex_col().gap(theme.spacing(8.0)).flex_none();
    if ctx.profiles.is_empty() {
        list = list.child(muted(theme, "No profiles found for this game."));
    }
    for (index, card) in ctx.profiles.iter().enumerate() {
        let selected = card.name == active;
        let game = if card.game_name.trim().is_empty() {
            card.name.as_str()
        } else {
            card.game_name.trim()
        };
        let title = if card.game_name.trim().is_empty() {
            card.name.clone()
        } else {
            format!("{} - {}", card.name, game)
        };
        let body = div()
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .p(theme.spacing(10.0))
            .rounded(theme.length(LengthToken::RadiusMd))
            .border(theme.scaled(1.0))
            .border_color(theme.color(if selected {
                ColorToken::Accent
            } else {
                ColorToken::BorderMuted
            }))
            .when(selected, |el| el.bg(theme.color(ColorToken::AccentSoft)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(theme.spacing(8.0))
                    .child(
                        styles::text(theme, TextRole::Body)
                            .apply(div())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(card.name.clone()),
                    )
                    .when(selected, |el| el.child(chip(theme, Tone::Accent, "Active"))),
            )
            .child(muted(theme, game.to_owned()))
            .child(
                styles::text(theme, TextRole::Caption)
                    .apply(div())
                    .child(format!("{}.toml", card.name)),
            );
        let name = card.name.clone();
        let screen = screen.clone();
        list = list.child(
            Focusable::new(
                card_focus_id(index),
                Zone::Content,
                A11y::new(Role::ListItem, title),
                body,
            )
            .aria(move |el| el.aria_selected(selected))
            .on_activate(move |_, cx| {
                let name = name.clone();
                screen.update(cx, |s, cx| s.send(HeroIntent::SelectProfile(name), cx));
            })
            .build(focus, window, cx),
        );
    }
    let workspace = screen.read(cx).profile_workspace().cloned();
    let editor = workspace
        .map(|workspace| ProfileWorkspaceView::build_embedded(&workspace, focus, window, cx))
        .unwrap_or_else(|| {
            section(theme, "Profile editor")
                .child(muted(theme, "Open in Classic UI to edit this profile."))
        });
    let dependencies = ctx
        .launch
        .as_ref()
        .and_then(|flow| flow.read(cx).prefix_deps().cloned())
        .and_then(|panel| {
            crate::screens::prefix_deps::PrefixDepsPanel::build(&panel, focus, window, cx)
        });
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(16.0))
        .child(list)
        .children(dependencies)
        .child(editor)
        .into_any_element()
}
