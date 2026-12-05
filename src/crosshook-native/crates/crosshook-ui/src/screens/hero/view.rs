//! Hero Detail page composition and tab dispatch.

use crosshook_view_model::hero::{HeroTab, TabStep};
use crosshook_widgets::focus::{FocusLayer, Zone};
use crosshook_widgets::form::{Tab, TabStrip};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::{
    header, history_tab, launch_tab, mods_panel, overview, placeholder, profiles_tab, trainer_tab,
    HeroContext, HeroScreen, NextHeroTab, PrevHeroTab, HERO_CONTEXT, TABS_LABEL, TABS_PREFIX,
};

/// Builds the page (header, tab strip, panel) and registers its controls with `focus`, in Tab
/// order. Empty when no game is open.
pub fn build(
    screen: &Entity<HeroScreen>,
    ctx: &HeroContext,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let (tab, tabs, scroll, tab_scroll) = {
        let s = screen.read(cx);
        match s.vm.tab() {
            Some(tab) => (
                tab,
                s.vm.visible_tabs(),
                s.scroll.clone(),
                s.tab_scroll.clone(),
            ),
            None => return div().into_any_element(),
        }
    };
    let header = header::build(screen, ctx, &theme, focus, window, cx);
    let select = screen.clone();
    let strip = TabStrip::new(
        TABS_PREFIX,
        tabs.iter().map(|&t| Tab::new(t, t.label())).collect(),
        tab,
    )
    .label(TABS_LABEL)
    .zone(Zone::Content)
    .scroll(&tab_scroll)
    .on_select(move |&t, window, cx| {
        select.update(cx, |s, cx| s.request_tab(t, window, cx));
    })
    .build(focus, window, cx);
    let panel = match tab {
        HeroTab::Overview => overview::build(screen, ctx, &theme, focus, window, cx),
        HeroTab::Profiles => profiles_tab::build(screen, ctx, &theme, focus, window, cx),
        HeroTab::LaunchOptions => launch_tab::build(screen, ctx, &theme, focus, window, cx),
        HeroTab::Trainer => {
            let trainer = screen.read(cx).trainer.clone();
            let trainer = trainer_tab::build(&trainer, screen, ctx, &theme, focus, window, cx);
            let state = screen.read(cx);
            let mods = state.mods.clone();
            let profile = state.vm.profile().and_then(|load| load.ready()).cloned();
            let mods = mods.map(|mods| {
                let executable = profile
                    .as_ref()
                    .map_or("", |profile| profile.game_path.as_str());
                let has_trainer = profile
                    .as_ref()
                    .is_some_and(|profile| !profile.trainer_path.is_empty());
                mods_panel::build(&mods, executable, has_trainer, focus, window, cx)
            });
            div()
                .flex()
                .flex_col()
                .gap(theme.spacing(12.0))
                .child(trainer)
                .children(mods)
                .into_any_element()
        }
        HeroTab::History => {
            let history = screen.read(cx).history.clone();
            history_tab::build(history, &theme, focus, window, cx)
        }
        other => placeholder::build(screen, other, ctx, &theme, focus, window, cx),
    };
    let (prev, next) = (screen.clone(), screen.clone());
    div()
        .id("hero.page")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .flex()
        .flex_col()
        .gap(theme.spacing(16.0))
        .key_context(HERO_CONTEXT)
        .on_action(move |_: &PrevHeroTab, window, cx| {
            prev.update(cx, |s, cx| s.request_cycle(TabStep::Prev, window, cx));
        })
        .on_action(move |_: &NextHeroTab, window, cx| {
            next.update(cx, |s, cx| s.request_cycle(TabStep::Next, window, cx));
        })
        .child(header)
        .child(
            div()
                .id("hero.tabs")
                .debug_selector(|| "hero.tabs".into())
                .flex_none()
                .child(strip),
        )
        .child(
            div()
                .debug_selector(|| "hero.panel".into())
                .flex_none()
                .child(panel),
        )
        .into_any_element()
}
