//! Bounded, toolkit-independent back and forward navigation.

use std::collections::VecDeque;

use crate::hero::HeroTab;
use crate::install::InstallTab;
use crate::library::LibraryFilter;
use crate::profile::AutosaveEvent;
use crate::settings::SettingsSection;
use crate::ViewModel;

/// Maximum number of entries in each history stack.
pub const HISTORY_CAP: usize = 50;

/// The game and tab displayed within a library route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroLocation {
    /// The profile identifying the game.
    pub profile: String,
    /// The selected Hero Detail tab.
    pub tab: HeroTab,
}

/// The view state retained when a route leaves the screen.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Viewport {
    /// Vertical scroll offset in the view's coordinate system.
    pub scroll_y: f32,
    /// The selected Library profile, when present.
    pub selection: Option<String>,
}

/// A location and the view state to restore when it is revisited.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteState<R> {
    /// The top-level page.
    pub route: R,
    /// The Hero Detail destination, when open.
    pub hero: Option<HeroLocation>,
    /// The Library filter active at this location. Only meaningful on the
    /// Library route (Hero Detail keeps the filter of the list it covers);
    /// other routes keep the default. Two Library locations that differ only
    /// by filter are different locations, so Back returns to the previous
    /// filter (YAN-2790).
    pub library_filter: LibraryFilter,
    /// The Settings section shown at this location. Only meaningful on the
    /// Settings route; other routes keep `None` (the first section). Two
    /// Settings locations that differ only by section are different
    /// locations, so Back returns to the previous section (M3-06).
    pub settings_section: Option<SettingsSection>,
    /// The Install & Run tab shown at this location. Only meaningful on the
    /// Install route; other routes keep the default (`Install`). Two Install
    /// locations that differ only by tab are different locations, so Back
    /// returns to the previous tab.
    pub install_tab: InstallTab,
    /// Scroll and selection within the current page.
    pub viewport: Viewport,
}

impl<R: PartialEq> RouteState<R> {
    /// Starts at the top of a page with no sub-route or selection.
    pub fn page(route: R) -> Self {
        Self {
            route,
            hero: None,
            library_filter: LibraryFilter::default(),
            settings_section: None,
            install_tab: InstallTab::default(),
            viewport: Viewport::default(),
        }
    }

    fn same_location(&self, other: &Self) -> bool {
        self.route == other.route
            && self.hero == other.hero
            && self.library_filter == other.library_filter
            && self.settings_section == other.settings_section
            && self.install_tab == other.install_tab
    }
}

/// An action the router can take.
#[derive(Debug, Clone, PartialEq)]
pub enum Navigation<R> {
    /// Record a user-initiated navigation.
    Push(RouteState<R>),
    /// Replace the current destination without adding a history entry.
    Redirect(RouteState<R>),
    /// Go to the preceding location.
    Back,
    /// Go to the next location.
    Forward,
    /// Snapshot scroll and selection without changing the destination.
    RememberViewport(Viewport),
    /// Remember the visible Hero tab without adding a navigation entry.
    RememberHeroTab(HeroTab),
    /// Snapshot the Library filter (set from the toolbar) into the current
    /// entry without adding a navigation entry, so leaving and returning —
    /// or pushing a quick-filter location — keeps it as the Back target.
    RememberLibraryFilter(LibraryFilter),
    /// Snapshot the Settings section (set from the section list) into the
    /// current entry without adding a navigation entry (M3-06).
    RememberSettingsSection(SettingsSection),
    /// Snapshot the Install & Run tab (set from the tab strip, or captured
    /// on departure) into the current entry without adding a navigation
    /// entry, so leaving and returning keeps it as the Back target.
    RememberInstallTab(InstallTab),
    /// Follow a renamed profile in existing entries and selections.
    ProfileRenamed {
        /// Previous name.
        from: String,
        /// Saved name.
        to: String,
    },
}

/// Effects the router applies in order on an actual transition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavigationEffect {
    /// Deliver this event to the departing editor before switching the view.
    Autosave(AutosaveEvent),
    /// Display the current route and restore its viewport.
    RestoreRoute,
}

/// The current location plus bounded back and forward stacks.
#[derive(Debug, Clone)]
pub struct NavHistory<R> {
    current: RouteState<R>,
    back: VecDeque<RouteState<R>>,
    forward: VecDeque<RouteState<R>>,
}

impl<R> NavHistory<R> {
    /// Starts at `current` with empty history.
    pub fn new(current: RouteState<R>) -> Self {
        Self {
            current,
            back: VecDeque::new(),
            forward: VecDeque::new(),
        }
    }

    /// The current route and its last known viewport.
    pub fn current(&self) -> &RouteState<R> {
        &self.current
    }

    /// Whether a back action can move.
    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// Whether a forward action can move.
    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Number of entries available to a back action.
    pub fn back_len(&self) -> usize {
        self.back.len()
    }

    /// Number of entries available to a forward action.
    pub fn forward_len(&self) -> usize {
        self.forward.len()
    }
}

impl<R: PartialEq> NavHistory<R> {
    /// Whether the intent would leave the current location.
    pub fn will_navigate(&self, intent: &Navigation<R>) -> bool {
        match intent {
            Navigation::Push(to) | Navigation::Redirect(to) => !self.current.same_location(to),
            Navigation::Back => self.can_go_back(),
            Navigation::Forward => self.can_go_forward(),
            Navigation::RememberViewport(_)
            | Navigation::RememberHeroTab(_)
            | Navigation::RememberLibraryFilter(_)
            | Navigation::RememberSettingsSection(_)
            | Navigation::RememberInstallTab(_)
            | Navigation::ProfileRenamed { .. } => false,
        }
    }
}

impl<R: PartialEq> ViewModel for NavHistory<R> {
    type Intent = Navigation<R>;
    type Effect = NavigationEffect;

    fn reduce(&mut self, intent: Self::Intent) -> Vec<Self::Effect> {
        let navigates = self.will_navigate(&intent);
        match intent {
            Navigation::Push(to) if navigates => {
                push_capped(&mut self.back, std::mem::replace(&mut self.current, to));
                self.forward.clear();
            }
            Navigation::Redirect(to) if navigates => {
                if self
                    .back
                    .back()
                    .is_some_and(|entry| entry.same_location(&to))
                {
                    self.back.pop_back();
                }
                if self
                    .forward
                    .back()
                    .is_some_and(|entry| entry.same_location(&to))
                {
                    self.forward.pop_back();
                }
                self.current = to;
            }
            Navigation::Back => {
                let Some(to) = self.back.pop_back() else {
                    return Vec::new();
                };
                push_capped(&mut self.forward, std::mem::replace(&mut self.current, to));
            }
            Navigation::Forward => {
                let Some(to) = self.forward.pop_back() else {
                    return Vec::new();
                };
                push_capped(&mut self.back, std::mem::replace(&mut self.current, to));
            }
            Navigation::RememberViewport(viewport) => {
                self.current.viewport = viewport;
                return Vec::new();
            }
            Navigation::RememberHeroTab(tab) => {
                if let Some(hero) = &mut self.current.hero {
                    hero.tab = tab;
                }
                return Vec::new();
            }
            Navigation::RememberLibraryFilter(filter) => {
                self.current.library_filter = filter;
                return Vec::new();
            }
            Navigation::RememberSettingsSection(section) => {
                self.current.settings_section = Some(section);
                return Vec::new();
            }
            Navigation::RememberInstallTab(tab) => {
                self.current.install_tab = tab;
                return Vec::new();
            }
            Navigation::ProfileRenamed { from, to } => {
                for entry in std::iter::once(&mut self.current)
                    .chain(&mut self.back)
                    .chain(&mut self.forward)
                {
                    if let Some(hero) = entry.hero.as_mut().filter(|hero| hero.profile == from) {
                        hero.profile.clone_from(&to);
                    }
                    if entry.viewport.selection.as_deref() == Some(&from) {
                        entry.viewport.selection = Some(to.clone());
                    }
                }
                return Vec::new();
            }
            Navigation::Push(_) | Navigation::Redirect(_) => return Vec::new(),
        }
        vec![
            NavigationEffect::Autosave(AutosaveEvent::Flush),
            NavigationEffect::RestoreRoute,
        ]
    }
}

fn push_capped<T>(stack: &mut VecDeque<T>, entry: T) {
    if stack.len() == HISTORY_CAP {
        stack.pop_front();
    }
    stack.push_back(entry);
}

#[cfg(test)]
mod tests;
