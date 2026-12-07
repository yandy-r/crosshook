//! Launch configuration strip, autosave chip and selected tab body.

use crosshook_view_model::launch::options::LaunchSubTab;
use crosshook_view_model::launch::LaunchMethod;
use crosshook_widgets::focus::{FocusLayer, Zone};
use crosshook_widgets::form::{Tab, TabStrip};
use crosshook_widgets::theme::{styles::Tone, Theme};
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, Window,
};

use super::{chip, protondb_card, LaunchSubTabs, CHIP_PREFIX, HEADING, TABS_LABEL, TABS_PREFIX};
use crate::screens::autosave_chip::AutosaveChip;

use super::command_args_tab::build as build_command_args;
use super::environment_tab::build as build_environment;
use super::gamescope_tab::build as build_gamescope;
use super::mangohud_tab::build as build_mangohud;
use super::offline_tab::build as build_offline;
use super::optimizations_tab::build as build_optimizations;
use super::section::{banner, hidden_heading};
use super::steam_options_tab::build as build_steam_options;

impl LaunchSubTabs {
    /// Builds the sub-tabs and registers their controls with `focus`: the
    /// hidden heading, the strip and the selected tab's body with the chip in
    /// its header. Empty while no profile is shown.
    pub fn build(
        tabs: &Entity<Self>,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let theme = Theme::global(cx).clone();
        let (
            strip,
            offline,
            environment,
            command_args,
            optimizations,
            mangohud,
            gamescope,
            steam_options,
            merged,
            overlays,
            tab_scroll,
        ) = {
            let this = tabs.read(cx);
            let Some(strip) = &this.strip else {
                return div().into_any_element();
            };
            (
                *strip,
                this.offline.clone(),
                this.environment.clone(),
                this.command_args.clone(),
                this.optimizations.clone(),
                this.mangohud.clone(),
                this.gamescope.clone(),
                this.steam_options.clone(),
                chip::read(this, cx),
                this.host.overlays.clone(),
                this.tab_scroll.clone(),
            )
        };
        let select = tabs.clone();
        let route = tabs.read(cx).host.on_select.clone();
        let strip = TabStrip::new(
            TABS_PREFIX,
            strip
                .tabs()
                .into_iter()
                .map(|tab| Tab::new(tab, tab.label()))
                .collect(),
            strip.selected(),
        )
        .label(TABS_LABEL)
        .zone(Zone::Content)
        .scroll(&tab_scroll)
        .on_select(move |&tab, window, cx| match &route {
            Some(route) if select.read(cx).selected() != Some(tab) => route(tab, window, cx),
            _ => select.update(cx, |this, cx| this.select(tab, cx)),
        })
        .build(focus, window, cx);
        let (retry, resolve) = (tabs.clone(), tabs.clone());
        let chip = AutosaveChip::new(CHIP_PREFIX, merged.status)
            .conflict(merged.conflict)
            .on_retry(move |_, cx| retry.update(cx, LaunchSubTabs::retry))
            .on_resolve(move |_, cx| resolve.update(cx, LaunchSubTabs::show_conflict))
            .build(&theme, focus, window, cx);
        let selected = tabs
            .read(cx)
            .strip
            .map(|strip| strip.selected())
            .unwrap_or(LaunchSubTab::Offline);
        let body = match selected {
            LaunchSubTab::Offline => build_offline(&offline, chip, &theme, focus, window, cx),
            LaunchSubTab::Environment => {
                let card = protondb_card::build(tabs, focus, window, cx);
                build_environment(&environment, chip, card, &theme, focus, window, cx)
            }
            LaunchSubTab::CommandArguments => build_command_args(
                &command_args,
                chip,
                overlays.as_ref(),
                &theme,
                focus,
                window,
                cx,
            ),
            LaunchSubTab::Optimizations => build_optimizations(
                &optimizations,
                chip,
                overlays.as_ref(),
                &theme,
                focus,
                window,
                cx,
            ),
            LaunchSubTab::MangoHud => build_mangohud(&mangohud, chip, &theme, focus, window, cx),
            LaunchSubTab::Gamescope => build_gamescope(&gamescope, chip, &theme, focus, window, cx),
            LaunchSubTab::SteamOptions => {
                build_steam_options(&steam_options, chip, &theme, focus, window, cx)
            }
        };
        let steam_warning = tabs
            .read(cx)
            .profile()
            .filter(|profile| profile.method == LaunchMethod::ProtonRun && profile.has_steam_app_id)
            .map(|_| {
                banner(
                    &theme,
                    "launch.options.steam.proton-run-warning",
                    "This profile has a Steam App ID. Use Steam App Launch (steam_applaunch) so Steam starts the game.",
                    Tone::Warning,
                )
            });
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(12.0))
            .debug_selector(|| "launch.options".into())
            .child(hidden_heading("launch.options.heading", HEADING))
            .children(steam_warning)
            // A column narrower than the strip (the deck bucket at a raised UI
            // scale) scrolls the strip sideways (`TabScroll`, YAN-3230).
            .child(
                div()
                    .debug_selector(|| "launch.tabs".into())
                    .w_full()
                    .child(strip),
            )
            .child(
                div()
                    .debug_selector(|| "launch.options.body".into())
                    .child(body),
            )
            .into_any_element()
    }
}
