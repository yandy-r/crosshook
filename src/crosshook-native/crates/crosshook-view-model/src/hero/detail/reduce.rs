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

/// How a reload treats what is already shown.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reload {
    /// Another profile: show loading states.
    Fresh,
    /// The same profile again: keep showing the loaded values until the new
    /// ones arrive (a save in the Profiles tab must not blank the page).
    KeepShown,
}

impl HeroDetailViewModel {
    /// Starts a new generation and reloads the active profile's summary and
    /// health.
    fn reload_profile(&mut self, mode: Reload) -> Vec<HeroEffect> {
        self.generation += 1;
        let generation = self.generation;
        let Some(open) = self.open.as_mut() else {
            return Vec::new();
        };
        if mode == Reload::Fresh || open.profile.ready().is_none() {
            open.profile = Load::Loading;
        }
        if mode == Reload::Fresh || open.health.ready().is_none() {
            open.health = Load::Loading;
        }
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

    /// Starts a new metadata generation and looks up the game's store
    /// metadata, when it has a numeric Steam App ID.
    fn reload_metadata(&mut self, mode: Reload) -> Option<HeroEffect> {
        self.metadata_generation += 1;
        let generation = self.metadata_generation;
        let open = self.open.as_mut()?;
        if !is_numeric_app_id(&open.app_id) {
            open.metadata = Load::Idle;
            return None;
        }
        if mode == Reload::Fresh || open.metadata.ready().is_none() {
            open.metadata = Load::Loading;
        }
        Some(HeroEffect::LoadMetadata {
            generation,
            app_id: open.app_id.clone(),
        })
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

    /// The open game, when `generation` is the latest profile generation (a
    /// reply to an older load is ignored).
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
            HeroIntent::Open {
                profile,
                app_id,
                tab,
            } => {
                let profile = profile.trim().to_owned();
                if profile.is_empty() {
                    return Vec::new();
                }
                let tab = self.requested_tab(&profile, tab);
                if self.game() == Some(profile.as_str()) {
                    self.show_tab(tab);
                    return Vec::new();
                }
                self.open = Some(OpenHero {
                    game: profile.clone(),
                    app_id: app_id.trim().to_owned(),
                    active: profile,
                    tab: HeroTab::Overview,
                    profile: Load::Idle,
                    health: Load::Idle,
                    metadata: Load::Idle,
                });
                self.show_tab(tab);
                let mut effects = self.reload_profile(Reload::Fresh);
                effects.extend(self.reload_metadata(Reload::Fresh));
                return effects;
            }
            HeroIntent::Close => {
                self.open = None;
                // Replies to the closed game's loads must not apply.
                self.generation += 1;
                self.metadata_generation += 1;
            }
            HeroIntent::SelectTab(tab) => self.show_tab(tab),
            HeroIntent::CycleTab(step) => self.cycle(step),
            HeroIntent::SelectProfile(name) => {
                let name = name.trim().to_owned();
                match self.open.as_mut() {
                    Some(open) if !name.is_empty() && open.active != name => {
                        open.active = name;
                        return self.reload_profile(Reload::Fresh);
                    }
                    _ => {}
                }
            }
            HeroIntent::ProfileRenamed { from, to } => {
                if let Some(tab) = self.remembered.remove(&from) {
                    self.remembered.insert(to.clone(), tab);
                }
                if let Some(open) = self.open.as_mut() {
                    if open.game == from {
                        open.game.clone_from(&to);
                    }
                    if open.active == from {
                        open.active = to;
                        return self.reload_profile(Reload::Fresh);
                    }
                }
            }
            HeroIntent::Refresh => {
                let mut effects = self.reload_profile(Reload::KeepShown);
                effects.extend(self.reload_metadata(Reload::KeepShown));
                return effects;
            }
            HeroIntent::ProfilesChanged(names) => {
                let affected = self
                    .active_profile()
                    .is_some_and(|active| names.is_empty() || names.iter().any(|n| n == active));
                if affected {
                    return self.reload_profile(Reload::KeepShown);
                }
            }
            HeroIntent::ProfileLoaded { generation, result } => {
                if let Some(open) = self.current_mut(generation) {
                    open.profile = match result {
                        Ok(profile) => Load::Ready(profile),
                        Err(error) => Load::Failed(error),
                    };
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
                if generation == self.metadata_generation {
                    if let Some(open) = self.open.as_mut() {
                        open.metadata = match result {
                            Ok(metadata) => Load::Ready(metadata),
                            Err(error) => Load::Failed(error),
                        };
                    }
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
