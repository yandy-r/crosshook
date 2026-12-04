//! The Launch options tab (M3-08, Classic `HeroDetailLaunchTab.tsx`): the
//! launch flow's section (buttons, warnings, the pipeline panel) above the
//! launch options sub-tabs ([`LaunchSubTabs`], M3-01 and M3-02), bound to the
//! Hero's active profile.
//!
//! - **Binding.** Each frame syncs the sub-tabs to the active profile once
//!   its summary is loaded (name, method, trainer path, art App ID). While
//!   another profile's summary loads, the sub-tabs are not drawn, so no edit
//!   lands on the outgoing profile under the incoming name.
//! - **Profile switch.** A new active profile is synced once its summary
//!   loads; [`LaunchSubTabs::sync_profile`] writes the outgoing profile's
//!   pending edits under its own name first (M3-01), and the view-models'
//!   generations drop late loads, so nothing is lost or cross-written.
//! - **Layout.** The sub-tab strip scrolls horizontally when the content
//!   column is narrower than the strip (the deck bucket); the shell keeps the
//!   inspector at desk and ultrawide widths. No backdrop of its own: the tab
//!   draws on the same page surface as the other Hero tabs, so no image is
//!   decoded for it.
//!
//! Tab selection, the sub-tab and the history entries are runtime-only.

use crosshook_view_model::hero::{HeroDetailViewModel, HeroTab};
use crosshook_view_model::profile::autosave::{ExternalChange, ProfileChangeKind};
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};

use super::{muted, HeroContext, HeroScreen};
use crate::screens::launch::subtabs::{LaunchProfile, LaunchSubTabs};

/// Shown while the active profile's summary loads.
const LOADING: &str = "Loading launch options…";

/// The sub-tabs' binding for the active profile: `None` until its summary
/// is loaded.
pub fn launch_profile(vm: &HeroDetailViewModel) -> Option<LaunchProfile> {
    let name = vm.active_profile()?;
    let profile = vm.profile()?.ready()?;
    Some(LaunchProfile {
        name: name.to_owned(),
        method: profile
            .method
            .unwrap_or(crosshook_view_model::launch::LaunchMethod::ProtonRun),
        trainer_host_path: profile.trainer_path.clone(),
        steam_app_id: profile.art_app_id.clone(),
        has_steam_app_id: profile.has_steam_app_id,
        trainer_version: None,
    })
}

/// The enabled launch optimizations of the active profile, as the Overview's
/// launch summary shows them: the sub-tabs' draft while they show that
/// profile (so a toggle shows at once), else the loaded summary.
pub fn shown_optimizations(screen: &HeroScreen, cx: &App) -> Option<Vec<String>> {
    let active = screen.vm.active_profile()?;
    let live = screen.launch_options.as_ref().and_then(|options| {
        let options = options.read(cx);
        let shown = options.profile().is_some_and(|p| p.name == active);
        let tab = options.optimizations().read(cx);
        (shown && tab.profile() == Some(active))
            .then(|| tab.current_ids())
            .flatten()
    });
    live.or_else(|| {
        screen
            .vm
            .profile()
            .and_then(|load| load.ready())
            .map(|profile| profile.launch_optimizations.clone())
    })
}

impl HeroScreen {
    /// The launch options sub-tabs (the shell's history restore, tests).
    pub fn launch_options(&self) -> Option<&Entity<LaunchSubTabs>> {
        self.launch_options.as_ref()
    }

    /// The focus id of the sub-tab strip's selected tab, when it is drawn.
    pub fn launch_options_focus_id(&self, cx: &App) -> Option<FocusId> {
        if self.vm.tab() != Some(HeroTab::LaunchOptions) {
            return None;
        }
        self.launch_options.as_ref()?.read(cx).selected_focus_id()
    }

    /// A rename of the profile the sub-tabs show (the Profiles editor):
    /// they follow it, so later edits save under the new name.
    pub(super) fn rename_launch_options(&self, from: &str, to: &str, cx: &mut App) {
        let Some(options) = self.launch_options.clone() else {
            return;
        };
        if options.read(cx).profile().is_none_or(|p| p.name != from) {
            return;
        }
        let change = ExternalChange {
            profile_name: Some(to.to_owned()),
            reason: ProfileChangeKind::Renamed {
                from: from.to_owned(),
            },
            revision: None,
            origin_save_id: None,
        };
        options.update(cx, |options, cx| options.on_external_change(change, cx));
    }
}

pub(super) fn build(
    screen: &Entity<HeroScreen>,
    ctx: &HeroContext,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (options, binding, active) = {
        let s = screen.read(cx);
        (
            s.launch_options.clone(),
            launch_profile(&s.vm),
            s.vm.active_profile().unwrap_or_default().to_owned(),
        )
    };
    let mut column = div()
        .debug_selector(|| "hero.launch-options".into())
        .flex()
        .flex_col()
        .gap(theme.spacing(16.0));
    if let Some(flow) = ctx.launch.clone() {
        column = column.child(crate::screens::launch::actions::build(
            &flow, theme, focus, window, cx,
        ));
    }
    let Some(options) = options else {
        return column.into_any_element();
    };
    if let Some(binding) = binding {
        options.update(cx, |options, cx| options.sync_profile(Some(binding), cx));
    }
    let shown = options
        .read(cx)
        .profile()
        .is_some_and(|profile| profile.name == active);
    if !shown {
        return column.child(muted(theme, LOADING)).into_any_element();
    }
    column
        .child(LaunchSubTabs::build(&options, focus, window, cx))
        .into_any_element()
}
