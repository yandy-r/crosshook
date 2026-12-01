//! [`HeroDetailViewModel::reduce`].

use super::{
    HeroDetailViewModel, HeroEffect, HeroIntent, HeroTab, Load, OpenHero, TabRequest, TabStep,
};
use crate::ViewModel;

/// Whether `app_id` is a Steam App ID store metadata can be looked up for
/// (Classic `/^\d+$/` on the trimmed id).
fn is_numeric_app_id(app_id: &str) -> bool {
    !app_id.is_empty() && app_id.bytes().all(|b| b.is_ascii_digit())
}

impl HeroDetailViewModel {
    /// Starts a new generation and reloads the active profile's summary and
    /// health. Store metadata follows the profile (it needs its App ID).
    fn reload(&mut self) -> Vec<HeroEffect> {
        self.generation += 1;
        let generation = self.generation;
        let Some(open) = self.open.as_mut() else {
            return Vec::new();
        };
        open.profile = Load::Loading;
        open.health = Load::Loading;
        open.metadata = Load::Idle;
        vec![
            HeroEffect::LoadProfile {
                generation,
                name: open.active.clone(),
            },
            HeroEffect::LoadHealth {
                generation,
                name: open.active.clone(),
            },
        ]
    }

    /// Shows `tab` when visible and remembers it for the open game.
    fn show_tab(&mut self, tab: HeroTab) {
        if !self.visible_tabs().contains(&tab) {
            return;
        }
        if let Some(open) = self.open.as_mut() {
            open.tab = tab;
            self.remembered.insert(open.game.clone(), tab);
        }
    }

    fn cycle(&mut self, step: TabStep) {
        let Some(current) = self.tab() else {
            return;
        };
        let tabs = self.visible_tabs();
        let Some(index) = tabs.iter().position(|&tab| tab == current) else {
            self.show_tab(tabs.first().copied().unwrap_or_default());
            return;
        };
        let next = match step {
            TabStep::Next => (index + 1) % tabs.len(),
            TabStep::Prev => (index + tabs.len() - 1) % tabs.len(),
        };
        self.show_tab(tabs[next]);
    }

    fn requested_tab(&self, game: &str, tab: TabRequest) -> HeroTab {
        match tab {
            TabRequest::Tab(tab) => tab,
            TabRequest::Remembered => self.remembered_tab(game).unwrap_or_default(),
        }
    }

    /// The open game, when `generation` is the latest (a reply to an older
    /// load is ignored).
    fn current_mut(&mut self, generation: u64) -> Option<&mut OpenHero> {
        if generation == self.generation {
            self.open.as_mut()
        } else {
            None
        }
    }
}

impl ViewModel for HeroDetailViewModel {
    type Intent = HeroIntent;
    type Effect = HeroEffect;

    fn reduce(&mut self, intent: HeroIntent) -> Vec<HeroEffect> {
        match intent {
            HeroIntent::Open { profile, tab } => {
                let tab = self.requested_tab(&profile, tab);
                if self.game() == Some(profile.as_str()) {
                    self.show_tab(tab);
                    return Vec::new();
                }
                self.open = Some(OpenHero {
                    game: profile.clone(),
                    active: profile,
                    tab: HeroTab::Overview,
                    profile: Load::Idle,
                    health: Load::Idle,
                    metadata: Load::Idle,
                });
                self.show_tab(tab);
                return self.reload();
            }
            HeroIntent::Close => {
                self.open = None;
                // Replies to the closed game's loads must not apply.
                self.generation += 1;
            }
            HeroIntent::SelectTab(tab) => self.show_tab(tab),
            HeroIntent::CycleTab(step) => self.cycle(step),
            HeroIntent::SelectProfile(name) => {
                let name = name.trim().to_owned();
                match self.open.as_mut() {
                    Some(open) if !name.is_empty() && open.active != name => {
                        open.active = name;
                        return self.reload();
                    }
                    _ => {}
                }
            }
            HeroIntent::Refresh => return self.reload(),
            HeroIntent::ProfilesChanged(names) => {
                let affected = self
                    .active_profile()
                    .is_some_and(|active| names.is_empty() || names.iter().any(|n| n == active));
                if affected {
                    return self.reload();
                }
            }
            HeroIntent::ProfileLoaded { generation, result } => {
                let Some(open) = self.current_mut(generation) else {
                    return Vec::new();
                };
                let app_id = result
                    .as_ref()
                    .ok()
                    .map(|profile| profile.art_app_id.trim().to_owned())
                    .filter(|id| is_numeric_app_id(id));
                open.profile = match result {
                    Ok(profile) => Load::Ready(profile),
                    Err(error) => Load::Failed(error),
                };
                // The tab may no longer be visible for the loaded method.
                if !self
                    .visible_tabs()
                    .contains(&self.tab().unwrap_or_default())
                {
                    self.show_tab(HeroTab::Overview);
                }
                if let Some(app_id) = app_id {
                    if let Some(open) = self.open.as_mut() {
                        open.metadata = Load::Loading;
                    }
                    return vec![HeroEffect::LoadMetadata { generation, app_id }];
                }
            }
            HeroIntent::HealthLoaded { generation, result } => {
                if let Some(open) = self.current_mut(generation) {
                    open.health = match result {
                        Ok(health) => Load::Ready(health),
                        Err(error) => Load::Failed(error),
                    };
                }
            }
            HeroIntent::MetadataLoaded { generation, result } => {
                if let Some(open) = self.current_mut(generation) {
                    open.metadata = match result {
                        Ok(metadata) => Load::Ready(metadata),
                        Err(error) => Load::Failed(error),
                    };
                }
            }
            HeroIntent::Launch => {
                let Some(profile) = self.active_profile().map(str::to_owned) else {
                    return Vec::new();
                };
                // Classic's header Launch also shows the launch surface.
                self.show_tab(HeroTab::LaunchOptions);
                return vec![HeroEffect::Launch { profile }];
            }
            HeroIntent::OpenInClassic => {
                if let Some(open) = self.open.as_ref() {
                    return vec![HeroEffect::OpenInClassic {
                        tab: open.tab,
                        profile: open.game.clone(),
                    }];
                }
            }
        }
        Vec::new()
    }
}
