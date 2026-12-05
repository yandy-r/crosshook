//! [`LibraryViewModel::reduce`] and the bookkeeping behind it.

use std::collections::BTreeSet;

use super::{
    select, LibraryEffect, LibraryFilter, LibraryIntent, LibraryNotice, LibraryViewModel,
    PendingFavorite, ProfileCard, NOTICE_HISTORY,
};
use crate::ViewModel;

impl LibraryViewModel {
    fn notify(&mut self, notice: LibraryNotice) {
        self.notice_seq += 1;
        if self.notices.len() == NOTICE_HISTORY {
            self.notices.pop_front();
        }
        self.notices.push_back((self.notice_seq, notice));
    }

    fn recompute(&mut self) {
        self.visible = select::visible_indices(
            &self.cards,
            &self.keys,
            &self.query,
            self.filter,
            self.sort,
            &self.running,
        );
    }

    fn recompute_if_running_filter(&mut self) {
        if self.filter == LibraryFilter::CurrentlyRunning {
            self.recompute();
        }
    }

    fn card_mut(&mut self, name: &str) -> Option<&mut ProfileCard> {
        self.cards.iter_mut().find(|card| card.name == name)
    }

    /// Card value for `name` after a save reply: the latest request while
    /// saves are in flight, the confirmed value once none are.
    fn settle_favorite(&mut self, name: &str, favorite: bool, saved: bool) {
        let Some(pending) = self.pending_favorites.get_mut(name) else {
            return;
        };
        if saved {
            pending.confirmed = favorite;
        }
        pending.in_flight -= 1;
        let shown = if pending.in_flight == 0 {
            let confirmed = pending.confirmed;
            self.pending_favorites.remove(name);
            confirmed
        } else {
            pending.latest
        };
        if let Some(card) = self.card_mut(name) {
            card.is_favorite = shown;
        }
    }

    fn request_running_sessions(&mut self) -> LibraryEffect {
        LibraryEffect::RequestRunningSessions {
            token: self.running.request_snapshot(),
        }
    }
}

impl ViewModel for LibraryViewModel {
    type Intent = LibraryIntent;
    type Effect = LibraryEffect;

    fn reduce(&mut self, intent: LibraryIntent) -> Vec<LibraryEffect> {
        match intent {
            LibraryIntent::ProfilesLoaded(Ok(mut cards)) => {
                self.loaded = true;
                // The load reports the stored value: it becomes the confirmed
                // one a failed save falls back to. It may predate saves still
                // in flight, so those cards show their latest request.
                // Profiles with nothing pending take the loaded value.
                for card in &mut cards {
                    if let Some(pending) = self.pending_favorites.get_mut(&card.name) {
                        pending.confirmed = card.is_favorite;
                        card.is_favorite = pending.latest;
                    }
                }
                self.keys = select::search_keys(&cards);
                self.cards = cards;
                self.load_error = None;
                self.recompute();
            }
            LibraryIntent::ProfilesLoaded(Err(error)) => self.load_error = Some(error),
            LibraryIntent::Refresh => return vec![LibraryEffect::LoadProfiles],
            LibraryIntent::ProfileRenamed { from, to } => {
                if !self.cards.iter().any(|card| card.name == to) {
                    if let Some(card) = self.card_mut(&from) {
                        card.name.clone_from(&to);
                        self.keys = select::search_keys(&self.cards);
                        self.recompute();
                    }
                }
                if self.selected.as_deref() == Some(&from) {
                    self.selected = Some(to);
                }
                return vec![LibraryEffect::LoadProfiles];
            }
            LibraryIntent::Start => return vec![self.request_running_sessions()],
            LibraryIntent::SetQuery(query) => {
                self.query = query;
                self.recompute();
            }
            LibraryIntent::SetFilter(filter) => {
                if filter == LibraryFilter::Favorites && !self.favorites_available {
                    return Vec::new();
                }
                self.filter = filter;
                self.recompute();
            }
            LibraryIntent::SetSort(sort) => {
                self.sort = sort;
                self.recompute();
            }
            LibraryIntent::ToggleFavorite(name) => {
                if !self.favorites_available {
                    return Vec::new();
                }
                let Some(card) = self.card_mut(&name) else {
                    return Vec::new();
                };
                let confirmed = card.is_favorite;
                card.is_favorite = !card.is_favorite;
                let favorite = card.is_favorite;
                let pending =
                    self.pending_favorites
                        .entry(name.clone())
                        .or_insert(PendingFavorite {
                            confirmed,
                            latest: favorite,
                            in_flight: 0,
                        });
                pending.latest = favorite;
                pending.in_flight += 1;
                self.recompute();
                return vec![LibraryEffect::SetFavorite { name, favorite }];
            }
            LibraryIntent::FavoriteSaved {
                name,
                favorite,
                result,
            } => {
                let saved = result.is_ok();
                self.settle_favorite(&name, favorite, saved);
                if let Err(error) = result {
                    self.notify(LibraryNotice::FavoriteNotSaved { name, error });
                }
                self.recompute();
            }
            LibraryIntent::RunningSnapshot {
                token,
                sessions,
                seq,
            } => {
                if self.running.apply_snapshot(token, sessions, seq) {
                    self.recompute_if_running_filter();
                }
            }
            LibraryIntent::Session(event) => {
                let request = self.running.apply(event);
                self.recompute_if_running_filter();
                if let Some(token) = request {
                    return vec![LibraryEffect::RequestRunningSessions { token }];
                }
            }
            LibraryIntent::RefreshFavorites => return vec![LibraryEffect::LoadFavorites],
            LibraryIntent::FavoritesLoaded(Ok(names)) => {
                let favorites: BTreeSet<String> = names.into_iter().collect();
                for card in &mut self.cards {
                    let stored = favorites.contains(&card.name);
                    match self.pending_favorites.get_mut(&card.name) {
                        Some(pending) => pending.confirmed = stored,
                        None => card.is_favorite = stored,
                    }
                }
                self.recompute();
            }
            LibraryIntent::FavoritesLoaded(Err(_)) => {}
            LibraryIntent::LoadViewMode => return vec![LibraryEffect::LoadViewMode],
            LibraryIntent::ViewModeLoaded(Ok(mode)) => {
                self.view_mode_loaded = true;
                if !self.view_mode_chosen {
                    self.view_mode = mode;
                }
            }
            LibraryIntent::ViewModeLoaded(Err(_)) => self.view_mode_loaded = true,
            LibraryIntent::SetViewMode(mode) => {
                self.view_mode_chosen = true;
                // Before the stored value is known, the shown mode may differ
                // from it: save the pick even when it matches the default.
                if mode != self.view_mode || !self.view_mode_loaded {
                    self.view_mode = mode;
                    return vec![LibraryEffect::SaveViewMode(mode)];
                }
            }
            LibraryIntent::ViewModeSaved { result, .. } => {
                if let Err(error) = result {
                    self.notify(LibraryNotice::ViewModeNotSaved(error));
                }
            }
            LibraryIntent::Select(name) => {
                self.selected.clone_from(&name);
                return name
                    .map(LibraryEffect::RecordLastUsedProfile)
                    .into_iter()
                    .collect();
            }
            LibraryIntent::SetFavoritesAvailable(available) => {
                self.favorites_available = available;
                if !available && self.filter == LibraryFilter::Favorites {
                    self.filter = LibraryFilter::All;
                    self.recompute();
                }
            }
        }
        Vec::new()
    }
}
