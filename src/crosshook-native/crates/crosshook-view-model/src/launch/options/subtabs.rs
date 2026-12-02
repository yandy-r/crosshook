//! The launch options sub-tab strip of Hero Detail's Launch options tab:
//! which sub-tabs a launch method shows, their order, and the selected one.
//!
//! Parity oracle: React `useTabVisibility.ts` and the tab state of
//! `LaunchSubTabs.tsx` (`useTabVisibility`, the active-tab reset, and the
//! `OFFLINE_AUTO_SWITCH_PATTERN`). The strip covers all seven sub-tabs so the
//! Gamescope, MangoHud and Optimizations bodies (M3-02) only add their views.
//!
//! The selected tab is runtime-only: nothing persists. It resets to the first
//! visible tab whenever the profile changes, and to the first visible tab
//! again when a launch-method change hides the selected one. An offline
//! concern (a failed readiness check, a low readiness score or a launch-path
//! warning) switches to the Offline tab once per concern; a manual tab change
//! arms the guard, so a returning concern never pulls the user back until the
//! concern has cleared.

use crate::launch::LaunchMethod;
use crate::ViewModel;

/// One launch options sub-tab, in strip order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(test, derive(serde::Deserialize), serde(rename_all = "kebab-case"))]
pub enum LaunchSubTab {
    /// Launch optimizations (`Launch Optimizations`); body ported by M3-02.
    Optimizations,
    /// Curated and custom command arguments; body ported by part 2 of YAN-885.
    CommandArguments,
    /// Custom environment variables and ProtonDB suggestions.
    Environment,
    /// MangoHud configuration; body ported by M3-02.
    #[cfg_attr(test, serde(rename = "mangohud"))]
    MangoHud,
    /// Gamescope configuration; body ported by M3-02.
    Gamescope,
    /// The Steam launch options line (Steam launches only).
    SteamOptions,
    /// Offline readiness.
    Offline,
}

impl LaunchSubTab {
    /// Every sub-tab, in strip order.
    pub const ALL: &'static [Self] = &[
        Self::Optimizations,
        Self::CommandArguments,
        Self::Environment,
        Self::MangoHud,
        Self::Gamescope,
        Self::SteamOptions,
        Self::Offline,
    ];

    /// The tab's label (`TAB_LABELS`).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Optimizations => "Optimizations",
            Self::CommandArguments => "Command Arguments",
            Self::Environment => "Environment",
            Self::MangoHud => "MangoHud",
            Self::Gamescope => "Gamescope",
            Self::SteamOptions => "Steam Options",
            Self::Offline => "Offline",
        }
    }

    /// The tab's Classic id (`LaunchSubTabId`), used for focus ids and fixtures.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Optimizations => "optimizations",
            Self::CommandArguments => "command-arguments",
            Self::Environment => "environment",
            Self::MangoHud => "mangohud",
            Self::Gamescope => "gamescope",
            Self::SteamOptions => "steam-options",
            Self::Offline => "offline",
        }
    }

    /// The tab with Classic id `id`.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|tab| tab.id() == id)
    }
}

/// The sub-tabs `method` shows, in strip order (`useTabVisibility`).
///
/// Environment and Offline show for every method. Optimizations, Command
/// Arguments, MangoHud and Gamescope need Proton or Steam; Steam Options shows
/// for Steam launches only.
#[must_use]
pub fn visible_launch_tabs(method: LaunchMethod) -> Vec<LaunchSubTab> {
    match method {
        LaunchMethod::Native => vec![LaunchSubTab::Environment, LaunchSubTab::Offline],
        LaunchMethod::ProtonRun => vec![
            LaunchSubTab::Optimizations,
            LaunchSubTab::CommandArguments,
            LaunchSubTab::Environment,
            LaunchSubTab::MangoHud,
            LaunchSubTab::Gamescope,
            LaunchSubTab::Offline,
        ],
        LaunchMethod::SteamApplaunch => LaunchSubTab::ALL.to_vec(),
    }
}

/// Inputs of [`LaunchSubTabState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchSubTabIntent {
    /// Another profile is shown, launching with `method`.
    ProfileChanged(LaunchMethod),
    /// The shown profile's launch method changed.
    MethodChanged(LaunchMethod),
    /// The user selected `tab`.
    Select(LaunchSubTab),
    /// Whether an offline concern is present (a readiness error, a readiness
    /// score under 60 or blocking reasons, or launch-path warnings).
    OfflineConcern(bool),
}

/// Which sub-tab is selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaunchSubTabState {
    method: LaunchMethod,
    selected: LaunchSubTab,
    /// The offline auto-switch already fired for the current concern, or the
    /// user chose a tab since (`autoSwitchedRef`).
    auto_switched: bool,
}

impl LaunchSubTabState {
    /// The strip for a profile launching with `method`, on its first visible tab.
    #[must_use]
    pub fn new(method: LaunchMethod) -> Self {
        Self {
            method,
            selected: first_visible(method),
            auto_switched: false,
        }
    }

    /// The launch method the strip is built for.
    #[must_use]
    pub const fn method(&self) -> LaunchMethod {
        self.method
    }

    /// The selected tab.
    #[must_use]
    pub const fn selected(&self) -> LaunchSubTab {
        self.selected
    }

    /// The tabs shown, in strip order.
    #[must_use]
    pub fn tabs(&self) -> Vec<LaunchSubTab> {
        visible_launch_tabs(self.method)
    }
}

fn first_visible(method: LaunchMethod) -> LaunchSubTab {
    visible_launch_tabs(method)[0]
}

impl ViewModel for LaunchSubTabState {
    type Intent = LaunchSubTabIntent;
    type Effect = ();

    fn reduce(&mut self, intent: LaunchSubTabIntent) -> Vec<()> {
        match intent {
            LaunchSubTabIntent::ProfileChanged(method) => {
                *self = Self::new(method);
            }
            LaunchSubTabIntent::MethodChanged(method) => {
                self.method = method;
                if !visible_launch_tabs(method).contains(&self.selected) {
                    self.selected = first_visible(method);
                    self.auto_switched = false;
                }
            }
            LaunchSubTabIntent::Select(tab) => {
                if visible_launch_tabs(self.method).contains(&tab) {
                    self.selected = tab;
                    self.auto_switched = true;
                }
            }
            LaunchSubTabIntent::OfflineConcern(true) => {
                if !self.auto_switched {
                    self.auto_switched = true;
                    self.selected = LaunchSubTab::Offline;
                }
            }
            LaunchSubTabIntent::OfflineConcern(false) => self.auto_switched = false,
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Script;

    fn tabs(method: LaunchMethod) -> Vec<LaunchSubTab> {
        visible_launch_tabs(method)
    }

    fn ids(tabs: &[LaunchSubTab]) -> Vec<&str> {
        tabs.iter().map(|tab| tab.id()).collect()
    }

    #[test]
    fn native_shows_environment_then_offline() {
        assert_eq!(ids(&tabs(LaunchMethod::Native)), ["environment", "offline"]);
    }

    #[test]
    fn proton_run_hides_steam_options() {
        assert_eq!(
            ids(&tabs(LaunchMethod::ProtonRun)),
            [
                "optimizations",
                "command-arguments",
                "environment",
                "mangohud",
                "gamescope",
                "offline",
            ]
        );
    }

    #[test]
    fn steam_applaunch_shows_all_seven_in_strip_order() {
        assert_eq!(tabs(LaunchMethod::SteamApplaunch), LaunchSubTab::ALL);
    }

    #[test]
    fn labels_and_ids_match_classic() {
        for &tab in LaunchSubTab::ALL {
            assert_eq!(LaunchSubTab::from_id(tab.id()), Some(tab));
        }
        assert_eq!(LaunchSubTab::CommandArguments.label(), "Command Arguments");
        assert_eq!(LaunchSubTab::SteamOptions.label(), "Steam Options");
        assert_eq!(LaunchSubTab::from_id("nope"), None);
    }

    #[test]
    fn the_first_visible_tab_is_selected_initially() {
        assert_eq!(
            LaunchSubTabState::new(LaunchMethod::SteamApplaunch).selected(),
            LaunchSubTab::Optimizations
        );
        assert_eq!(
            LaunchSubTabState::new(LaunchMethod::Native).selected(),
            LaunchSubTab::Environment
        );
    }

    #[test]
    fn a_concern_switches_to_offline_once_until_it_clears() {
        Script::new(LaunchSubTabState::new(LaunchMethod::ProtonRun))
            .step(LaunchSubTabIntent::OfflineConcern(true), [])
            .assert_state(|s| assert_eq!(s.selected(), LaunchSubTab::Offline))
            .step(LaunchSubTabIntent::OfflineConcern(true), [])
            .assert_state(|s| assert_eq!(s.selected(), LaunchSubTab::Offline))
            // A manual change after the switch arms the guard.
            .step(LaunchSubTabIntent::Select(LaunchSubTab::Environment), [])
            .assert_state(|s| assert_eq!(s.selected(), LaunchSubTab::Environment))
            .step(LaunchSubTabIntent::OfflineConcern(true), [])
            .assert_state(|s| assert_eq!(s.selected(), LaunchSubTab::Environment))
            // The guard resets when the concern clears, so the next one switches again.
            .step(LaunchSubTabIntent::OfflineConcern(false), [])
            .assert_state(|s| assert_eq!(s.selected(), LaunchSubTab::Environment))
            .step(LaunchSubTabIntent::OfflineConcern(true), [])
            .assert_state(|s| assert_eq!(s.selected(), LaunchSubTab::Offline))
            .into_inner();
    }

    #[test]
    fn a_manual_switch_before_any_concern_blocks_the_first_auto_switch() {
        Script::new(LaunchSubTabState::new(LaunchMethod::ProtonRun))
            .step(LaunchSubTabIntent::Select(LaunchSubTab::Gamescope), [])
            .step(LaunchSubTabIntent::OfflineConcern(true), [])
            .assert_state(|s| assert_eq!(s.selected(), LaunchSubTab::Gamescope))
            .into_inner();
    }

    #[test]
    fn a_method_change_that_hides_the_selected_tab_selects_the_first_visible() {
        let steam = LaunchSubTabState::new(LaunchMethod::SteamApplaunch);
        Script::new(steam)
            .step(LaunchSubTabIntent::Select(LaunchSubTab::SteamOptions), [])
            .step(
                LaunchSubTabIntent::MethodChanged(LaunchMethod::ProtonRun),
                [],
            )
            .assert_state(|s| {
                assert_eq!(s.method(), LaunchMethod::ProtonRun);
                assert_eq!(s.selected(), LaunchSubTab::Optimizations);
            })
            .step(LaunchSubTabIntent::OfflineConcern(true), [])
            .assert_state(|s| assert_eq!(s.selected(), LaunchSubTab::Offline))
            .into_inner();
    }

    #[test]
    fn a_method_change_that_keeps_the_selected_tab_changes_nothing_else() {
        Script::new(LaunchSubTabState::new(LaunchMethod::ProtonRun))
            .step(LaunchSubTabIntent::Select(LaunchSubTab::Environment), [])
            .step(
                LaunchSubTabIntent::MethodChanged(LaunchMethod::SteamApplaunch),
                [],
            )
            .assert_state(|s| {
                assert_eq!(s.tabs(), LaunchSubTab::ALL);
                assert_eq!(s.selected(), LaunchSubTab::Environment);
            })
            .step(LaunchSubTabIntent::OfflineConcern(true), [])
            .assert_state(|s| assert_eq!(s.selected(), LaunchSubTab::Environment))
            .into_inner();
    }

    #[test]
    fn a_profile_change_resets_to_the_first_visible_tab_and_the_guard() {
        Script::new(LaunchSubTabState::new(LaunchMethod::SteamApplaunch))
            .step(LaunchSubTabIntent::OfflineConcern(true), [])
            .step(LaunchSubTabIntent::ProfileChanged(LaunchMethod::Native), [])
            .assert_state(|s| {
                assert_eq!(s.method(), LaunchMethod::Native);
                assert_eq!(s.selected(), LaunchSubTab::Environment);
            })
            .step(LaunchSubTabIntent::OfflineConcern(true), [])
            .assert_state(|s| assert_eq!(s.selected(), LaunchSubTab::Offline))
            .into_inner();
    }

    #[test]
    fn selecting_an_invisible_tab_is_ignored() {
        Script::new(LaunchSubTabState::new(LaunchMethod::Native))
            .step(LaunchSubTabIntent::Select(LaunchSubTab::SteamOptions), [])
            .assert_state(|s| {
                assert_eq!(s.selected(), LaunchSubTab::Environment);
                // The ignored select does not arm the guard.
            })
            .step(LaunchSubTabIntent::OfflineConcern(true), [])
            .assert_state(|s| assert_eq!(s.selected(), LaunchSubTab::Offline))
            .into_inner();
    }
}
