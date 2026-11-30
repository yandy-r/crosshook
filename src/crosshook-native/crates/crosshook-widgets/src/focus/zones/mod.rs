//! [`FocusZones`]: the pure focus model.
//!
//! The model owns which item is focused, what each base zone last focused on each route, and
//! the stack of open modal scopes. Every operation takes the current frame's [`FocusItem`] list
//! (in registration order, which is the Tab order) and is O(n) in it, with no allocation beyond a
//! filtered view, so a move among 500 focusables costs microseconds.
//!
//! The model never focuses a disabled item, an item outside the topmost modal scope, or (with no
//! modal open) an item in a modal zone. When the focused item disappears or becomes disabled,
//! [`FocusZones::sync`] repairs focus from the zone's memory.

use std::collections::HashMap;

use super::geometry::{lies_beyond, score, wrap_origin, Dir, Rect};
use super::item::{FocusId, FocusItem, RouteKey, Zone};

#[cfg(test)]
mod tests;

/// A modal scope opened by [`FocusZones::open_modal`].
#[derive(Debug, Clone, PartialEq, Eq)]
struct ModalScope {
    zone: Zone,
    layer: u32,
    /// What was focused when the scope opened, restored when it closes.
    restore: Option<FocusId>,
    restore_zone: Zone,
}

/// The focus model: focused item, per-route zone memory and the modal stack.
#[derive(Debug, Clone)]
pub struct FocusZones {
    route: RouteKey,
    focused: Option<FocusId>,
    /// The zone focus belongs to when nothing valid is focused (after a route switch, a modal
    /// change or a removed item); [`FocusZones::sync`] lands there.
    zone_hint: Zone,
    /// Last focus of each base zone, per route. Modal zones are not remembered: a dialog starts
    /// on its first item every time it opens.
    memory: HashMap<(RouteKey, Zone), FocusId>,
    modals: Vec<ModalScope>,
}

impl FocusZones {
    /// A model on `route` with nothing focused, starting in the content zone.
    pub fn new(route: impl Into<RouteKey>) -> Self {
        Self {
            route: route.into(),
            focused: None,
            zone_hint: Zone::Content,
            memory: HashMap::new(),
            modals: Vec::new(),
        }
    }

    pub fn route(&self) -> &RouteKey {
        &self.route
    }

    /// The focused item, if any.
    pub fn focused(&self) -> Option<&FocusId> {
        self.focused.as_ref()
    }

    /// The zone focus is in (or lands in on the next [`FocusZones::sync`]).
    pub fn zone(&self) -> Zone {
        self.zone_hint
    }

    /// The topmost open modal scope, as `(zone, layer)`.
    pub fn modal(&self) -> Option<(Zone, u32)> {
        self.modals.last().map(|m| (m.zone, m.layer))
    }

    /// What `zone` last focused on the current route.
    pub fn remembered(&self, zone: Zone) -> Option<&FocusId> {
        self.memory.get(&(self.route.clone(), zone))
    }

    /// Whether `item` may be focused now: enabled, and inside the active scope (the topmost modal,
    /// or the base zones when no modal is open).
    pub fn is_reachable(&self, item: &FocusItem) -> bool {
        in_scope(self.modal(), item)
    }

    /// The reachable items. The iterator borrows only `items`, so callers may mutate `self` while
    /// holding what it yields.
    fn reachable<'a>(&self, items: &'a [FocusItem]) -> impl Iterator<Item = &'a FocusItem> + 'a {
        let scope = self.modal();
        items.iter().filter(move |item| in_scope(scope, item))
    }

    fn current<'a>(&self, items: &'a [FocusItem]) -> Option<&'a FocusItem> {
        let focused = self.focused.as_ref()?;
        self.reachable(items).find(|item| &item.id == focused)
    }

    fn set(&mut self, item: &FocusItem) -> FocusId {
        if !item.zone.is_modal() {
            self.memory
                .insert((self.route.clone(), item.zone), item.id.clone());
        }
        self.focused = Some(item.id.clone());
        self.zone_hint = item.zone;
        item.id.clone()
    }

    /// Focuses `id` if it is reachable (a click, or the app moving focus). Returns whether it did.
    pub fn focus(&mut self, items: &[FocusItem], id: &FocusId) -> bool {
        match self.reachable(items).find(|item| &item.id == id) {
            Some(item) => {
                self.set(item);
                true
            }
            None => false,
        }
    }

    /// Repairs focus after the item list changed. If the focused item is still reachable nothing
    /// happens and `None` is returned. Otherwise focus moves to the zone's remembered item, then
    /// its first item, then the first reachable item anywhere in scope, and that id is returned.
    /// With nothing reachable, focus is cleared.
    pub fn sync(&mut self, items: &[FocusItem]) -> Option<FocusId> {
        if self.current(items).is_some() {
            return None;
        }
        let zone = self.zone_hint;
        let remembered = self.remembered(zone).cloned();
        let target = remembered
            .and_then(|id| self.reachable(items).find(|item| item.id == id))
            .or_else(|| self.reachable(items).find(|item| item.zone == zone))
            .or_else(|| self.reachable(items).next())
            .cloned();
        match target {
            Some(item) => Some(self.set(&item)),
            None => {
                self.focused = None;
                None
            }
        }
    }

    /// Tab (`forward`) or Shift+Tab: the next reachable item in registration order, wrapping.
    pub fn next(&mut self, items: &[FocusItem], forward: bool) -> Option<FocusId> {
        let reachable: Vec<&FocusItem> = self.reachable(items).collect();
        if reachable.is_empty() {
            return None;
        }
        let n = reachable.len();
        let position = self
            .focused
            .as_ref()
            .and_then(|focused| reachable.iter().position(|item| &item.id == focused));
        let index = match (position, forward) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(p), true) => (p + 1) % n,
            (Some(p), false) => (p + n - 1) % n,
        };
        let item = reachable[index].clone();
        Some(self.set(&item))
    }

    /// Arrow keys / D-pad.
    ///
    /// 1. The best-scoring item in `dir` within the current zone (see [`score`]).
    /// 2. Otherwise, with no modal open, hand off across the zone edge: among the base zones that
    ///    lie wholly in `dir` from the current zone (the sidebar left of the content, say), take
    ///    the best item in `dir`. If its zone's remembered item also lies in `dir`, focus that
    ///    instead.
    /// 3. Otherwise wrap within the zone, to the item nearest the opposite edge in the same row
    ///    or column.
    ///
    /// With nothing focused, this focuses like [`FocusZones::sync`].
    pub fn arrow(&mut self, items: &[FocusItem], dir: Dir) -> Option<FocusId> {
        let Some(current) = self.current(items).cloned() else {
            return self.sync(items).or_else(|| self.focused.clone());
        };
        let from = current.rect;
        let best_in = |candidates: &mut dyn Iterator<Item = &FocusItem>, origin: Rect| {
            candidates
                .filter(|item| item.id != current.id)
                .filter_map(|item| score(origin, item.rect, dir).map(|s| (s, item)))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, item)| item.clone())
        };
        let zone_bounds = |zone: Zone| {
            self.reachable(items)
                .filter(|i| i.zone == zone)
                .map(|i| i.rect)
                .reduce(|a, b| a.union(&b))
        };
        let bounds = zone_bounds(current.zone)?;

        let in_zone = best_in(
            &mut self.reachable(items).filter(|i| i.zone == current.zone),
            from,
        );
        if let Some(item) = in_zone {
            return Some(self.set(&item));
        }

        if self.modals.is_empty() {
            let across: Vec<Zone> = Zone::CYCLE
                .into_iter()
                .filter(|zone| *zone != current.zone)
                .filter(|zone| {
                    zone_bounds(*zone).is_some_and(|other| lies_beyond(bounds, other, dir))
                })
                .collect();
            let elsewhere = best_in(
                &mut self.reachable(items).filter(|i| across.contains(&i.zone)),
                from,
            );
            if let Some(best) = elsewhere {
                let remembered = self
                    .remembered(best.zone)
                    .and_then(|id| self.reachable(items).find(|item| &item.id == id))
                    .filter(|item| score(from, item.rect, dir).is_some())
                    .cloned();
                let item = remembered.unwrap_or(best);
                return Some(self.set(&item));
            }
        }

        let origin = wrap_origin(from, bounds, dir);
        let wrapped = best_in(
            &mut self.reachable(items).filter(|i| i.zone == current.zone),
            origin,
        )?;
        Some(self.set(&wrapped))
    }

    /// Home (`last == false`) or End: the first or last reachable item of the current zone.
    pub fn edge(&mut self, items: &[FocusItem], last: bool) -> Option<FocusId> {
        let zone = self.current(items).map_or(self.zone_hint, |item| item.zone);
        let mut in_zone = self.reachable(items).filter(|item| item.zone == zone);
        let item = if last { in_zone.last() } else { in_zone.next() }?.clone();
        Some(self.set(&item))
    }

    /// F6 (`forward`) or Shift+F6: the next base zone that has a reachable item, landing on its
    /// remembered item or its first one. Does nothing while a modal is open (the trap holds).
    pub fn cycle_zone(&mut self, items: &[FocusItem], forward: bool) -> Option<FocusId> {
        if !self.modals.is_empty() {
            return None;
        }
        let cycle = Zone::CYCLE;
        let current = cycle.iter().position(|zone| *zone == self.zone_hint);
        for step in 1..=cycle.len() {
            let index = match current {
                Some(c) if forward => (c + step) % cycle.len(),
                Some(c) => (c + cycle.len() * 2 - step) % cycle.len(),
                None => step - 1,
            };
            let zone = cycle[index];
            let remembered = self.remembered(zone).cloned();
            let target = remembered
                .and_then(|id| {
                    self.reachable(items)
                        .find(|item| item.id == id && item.zone == zone)
                })
                .or_else(|| self.reachable(items).find(|item| item.zone == zone))
                .cloned();
            if let Some(item) = target {
                return Some(self.set(&item));
            }
        }
        None
    }

    /// Switches the route. Focus moves to what the current zone remembered on the new route; the
    /// next [`FocusZones::sync`] validates it against the new route's items.
    pub fn set_route(&mut self, route: impl Into<RouteKey>) {
        let route = route.into();
        if route == self.route {
            return;
        }
        self.route = route;
        self.focused = self.remembered(self.zone_hint).cloned();
    }

    /// Opens a modal scope (`zone` must be [`Zone::Overlay`] or [`Zone::Palette`]) at `layer`.
    /// Focus is trapped in that scope until [`FocusZones::close_modal`]; the next
    /// [`FocusZones::sync`] lands on its first item.
    pub fn open_modal(&mut self, zone: Zone, layer: u32) {
        debug_assert!(
            zone.is_modal(),
            "open_modal needs a modal zone, got {zone:?}"
        );
        self.modals.push(ModalScope {
            zone,
            layer,
            restore: self.focused.take(),
            restore_zone: self.zone_hint,
        });
        self.zone_hint = zone;
    }

    /// Closes the topmost modal scope and restores the focus it saved. Returns whether a scope
    /// was open. The next [`FocusZones::sync`] validates the restored focus.
    pub fn close_modal(&mut self) -> bool {
        let Some(scope) = self.modals.pop() else {
            return false;
        };
        self.focused = scope.restore;
        self.zone_hint = scope.restore_zone;
        true
    }
}

/// Whether `item` is focusable under `scope` (the topmost modal as `(zone, layer)`, or `None` for
/// the base zones).
fn in_scope(scope: Option<(Zone, u32)>, item: &FocusItem) -> bool {
    if item.disabled {
        return false;
    }
    match scope {
        Some((zone, layer)) => item.zone == zone && item.layer == layer,
        None => !item.zone.is_modal(),
    }
}
