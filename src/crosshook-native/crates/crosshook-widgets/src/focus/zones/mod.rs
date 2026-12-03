//! [`FocusZones`]: the pure focus model.
//!
//! The model owns three things:
//!
//! - which item is focused;
//! - what each base zone last focused (per route for the content and inspector zones, and
//!   across routes for the sidebar, which is the same on every route), and the default each
//!   route may declare for a zone ([`FocusZones::register_default`]);
//! - the stack of open modal scopes.
//!
//! Every operation takes the current frame's [`FocusItem`] list (in registration order, which
//! is the Tab order). Each is O(n) in it, at most a few linear passes, so a move among 500
//! focusables costs microseconds.
//!
//! The model never focuses:
//!
//! - a disabled item;
//! - an item outside the topmost modal scope;
//! - with no modal open, an item in a modal zone.
//!
//! When the focused item disappears or becomes disabled, [`FocusZones::sync`] repairs focus from
//! the zone's remembered item, then the current route's declared default, then the zone's first
//! reachable item. Zone cycling and route switches resolve the same way. A remembered or default
//! target that is gone or disabled is skipped the same as any other unreachable item.

use std::collections::HashMap;

use super::geometry::{lies_beyond, overlaps_across, score, wrap_origin, Dir, Rect};
use super::item::{FocusId, FocusItem, ModalSection, ModalZone, RouteKey, Zone};

mod sections;

#[cfg(test)]
mod default_tests;
#[cfg(test)]
mod modal_tests;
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
    /// The sections this modal declared, in cycling order; empty when it did not opt in.
    sections: Vec<ModalSection>,
    /// Last focus of each section, for this scope only: a dialog starts fresh every time.
    memory: HashMap<ModalSection, FocusId>,
    /// The section focus was last in, so repair stays in it when the focused item goes away.
    section_hint: Option<ModalSection>,
}

/// The focus model: focused item, zone memory, declared defaults and the modal stack.
#[derive(Debug, Clone)]
pub struct FocusZones {
    route: RouteKey,
    focused: Option<FocusId>,
    /// The zone focus belongs to when nothing valid is focused (after a route switch, a modal
    /// change or a removed item); [`FocusZones::sync`] lands there.
    zone_hint: Zone,
    /// Last focus of each base zone, keyed by [`FocusZones::memory_key`]. Modal zones are not
    /// remembered: a dialog starts on its first item every time it opens.
    memory: HashMap<(RouteKey, Zone), FocusId>,
    /// The focus each route declared for a zone ([`FocusZones::register_default`]), used when the
    /// zone has no valid memory there. Runtime-only trusted metadata, never persisted.
    defaults: HashMap<(RouteKey, Zone), FocusId>,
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
            defaults: HashMap::new(),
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

    /// Whether `id` is focused or is what an open modal scope restores when it closes.
    pub fn holds(&self, id: &FocusId) -> bool {
        self.focused.as_ref() == Some(id)
            || self.modals.iter().any(|m| m.restore.as_ref() == Some(id))
    }

    /// The zone focus is in (or lands in on the next [`FocusZones::sync`]).
    pub fn zone(&self) -> Zone {
        self.zone_hint
    }

    /// The topmost open modal scope, as `(zone, layer)`.
    pub fn modal(&self) -> Option<(Zone, u32)> {
        self.modals.last().map(|m| (m.zone, m.layer))
    }

    /// The sections the topmost modal declared, in cycling order; empty when no modal is open
    /// or it did not opt in.
    pub fn modal_sections(&self) -> &[ModalSection] {
        self.modals.last().map_or(&[], |m| &m.sections)
    }

    /// Whether the topmost modal opted into section cycling with at least two sections.
    pub fn modal_cycles_sections(&self) -> bool {
        self.modal_sections().len() >= 2
    }

    /// The section focus is in (or lands in on the next [`FocusZones::sync`]) of the topmost
    /// modal; `None` outside a sectioned modal.
    pub fn modal_section(&self) -> Option<&ModalSection> {
        self.modals.last()?.section_hint.as_ref()
    }

    /// What `section` of the topmost modal last focused.
    pub fn modal_remembered(&self, section: &ModalSection) -> Option<&FocusId> {
        self.modals.last()?.memory.get(section)
    }

    /// The sidebar is the same on every route, so its memory is shared. Every other base zone
    /// remembers per route.
    fn memory_key(&self, zone: Zone) -> (RouteKey, Zone) {
        match zone {
            Zone::Sidebar => (RouteKey::default(), zone),
            _ => (self.route.clone(), zone),
        }
    }

    /// What `zone` last focused (on the current route, except for the shared sidebar memory).
    pub fn remembered(&self, zone: Zone) -> Option<&FocusId> {
        self.memory.get(&self.memory_key(zone))
    }

    /// Declares `id` as where `zone` on `route` lands when it has no valid remembered item there
    /// (see [`FocusZones::sync`]). A later registration for the same route and zone replaces an
    /// earlier one. The target is still validated like any other: a default that is missing or
    /// disabled falls back to the zone's first item.
    pub fn register_default(
        &mut self,
        route: impl Into<RouteKey>,
        zone: Zone,
        id: impl Into<FocusId>,
    ) {
        self.defaults.insert((route.into(), zone), id.into());
    }

    /// The current route's declared default for `zone`, if any.
    fn default_for(&self, zone: Zone) -> Option<&FocusId> {
        self.defaults.get(&(self.route.clone(), zone))
    }

    /// Where focus lands when it enters `zone` with nothing valid focused there: the zone's
    /// remembered item, then the current route's declared default, then the zone's first
    /// reachable item. Like [`FocusZones::reachable`], the result borrows only `items`.
    fn landing<'a>(&self, items: &'a [FocusItem], zone: Zone) -> Option<&'a FocusItem> {
        self.remembered(zone)
            .into_iter()
            .chain(self.default_for(zone))
            .find_map(|id| self.in_zone(items, zone).find(|item| &item.id == id))
            .or_else(|| self.in_zone(items, zone).next())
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

    /// The reachable items that spatial and zone navigation may pick: all but the Tab-only ones.
    pub(super) fn navigable<'a>(
        &self,
        items: &'a [FocusItem],
    ) -> impl Iterator<Item = &'a FocusItem> + 'a {
        self.reachable(items).filter(|item| !item.tab_only)
    }

    fn in_zone<'a>(
        &self,
        items: &'a [FocusItem],
        zone: Zone,
    ) -> impl Iterator<Item = &'a FocusItem> + 'a {
        self.navigable(items).filter(move |item| item.zone == zone)
    }

    pub(super) fn current<'a>(&self, items: &'a [FocusItem]) -> Option<&'a FocusItem> {
        let focused = self.focused.as_ref()?;
        self.reachable(items).find(|item| &item.id == focused)
    }

    pub(super) fn set(&mut self, item: &FocusItem) -> FocusId {
        if !item.zone.is_modal() && !item.tab_only {
            let key = self.memory_key(item.zone);
            self.memory.insert(key, item.id.clone());
        }
        if item.zone.is_modal() && !item.tab_only {
            if let Some(scope) = self.modals.last_mut() {
                if scope.zone == item.zone && scope.layer == item.layer {
                    scope.section_hint = item.section.clone();
                    if let Some(section) = &item.section {
                        scope.memory.insert(section.clone(), item.id.clone());
                    }
                }
            }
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

    /// Repairs focus after the item list changed.
    ///
    /// If the focused item is still reachable, nothing happens and `None` is returned. Otherwise
    /// focus moves to the first of these that exists, and that id is returned:
    ///
    /// 1. the zone's remembered item;
    /// 2. the current route's declared default for the zone;
    /// 3. the zone's first item;
    /// 4. the first reachable item anywhere in scope.
    ///
    /// With nothing reachable, focus is cleared.
    pub fn sync(&mut self, items: &[FocusItem]) -> Option<FocusId> {
        if self.current(items).is_some() {
            return None;
        }
        // Inside a sectioned modal, repair stays in the hinted section before falling back to
        // the modal's first reachable item, so a stage change does not jump to the header.
        let section_target = self
            .modal_section()
            .cloned()
            .and_then(|section| self.section_landing(items, &section).cloned());
        let target = section_target
            .or_else(|| self.landing(items, self.zone_hint).cloned())
            .or_else(|| self.navigable(items).next().cloned());
        match target {
            Some(item) => Some(self.set(&item)),
            None => {
                self.focused = None;
                None
            }
        }
    }

    /// Tab (`forward`) or Shift+Tab: the next reachable item in registration order, wrapping.
    /// The search starts at the focused item's position even when it just became unreachable
    /// (disabled, or behind a modal), so Tab from it still moves forward.
    pub fn next(&mut self, items: &[FocusItem], forward: bool) -> Option<FocusId> {
        let scope = self.modal();
        let n = items.len();
        let start = self
            .focused
            .as_ref()
            .and_then(|focused| items.iter().position(|item| &item.id == focused));
        let index = (0..n)
            .map(|k| match (start, forward) {
                (None, true) => k,
                (None, false) => n - 1 - k,
                (Some(p), true) => (p + 1 + k) % n,
                (Some(p), false) => (p + n - 1 - k) % n,
            })
            .find(|&i| items[i].tab_stop && in_scope(scope, &items[i]))?;
        let item = items[index].clone();
        Some(self.set(&item))
    }

    /// Arrow keys / D-pad.
    ///
    /// 1. The best-scoring item in `dir` within the current zone (see [`score`]).
    /// 2. Otherwise, with no modal open, hand off across the zone edge. Among the base zones that
    ///    lie wholly in `dir` from the current zone (the sidebar left of the content, say), take
    ///    the best item in `dir`. If its zone's remembered item also lies in `dir`, focus that
    ///    instead.
    /// 3. Otherwise wrap within the zone, to the item nearest the opposite edge that shares a row
    ///    (Left/Right) or a column (Up/Down) with the focused item. With none, focus stays and
    ///    `None` is returned. Left in a vertical list does nothing.
    ///
    /// With nothing focused, this focuses like [`FocusZones::sync`].
    pub fn arrow(&mut self, items: &[FocusItem], dir: Dir) -> Option<FocusId> {
        let Some(current) = self.current(items).cloned() else {
            return self.sync(items).or_else(|| self.focused.clone());
        };
        let target = self
            .best_from(
                self.in_zone(items, current.zone),
                &current,
                current.rect,
                dir,
            )
            .or_else(|| self.hand_off(items, &current, dir))
            .or_else(|| self.wrap(items, &current, dir))?;
        Some(self.set(&target))
    }

    /// The best-scoring candidate in `dir` from `origin`, excluding `current`.
    fn best_from<'a>(
        &self,
        candidates: impl Iterator<Item = &'a FocusItem>,
        current: &FocusItem,
        origin: Rect,
        dir: Dir,
    ) -> Option<FocusItem> {
        candidates
            .filter(|item| item.id != current.id)
            .filter_map(|item| score(origin, item.rect, dir).map(|s| (s, item)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, item)| item.clone())
    }

    fn zone_bounds(&self, items: &[FocusItem], zone: Zone) -> Option<Rect> {
        self.in_zone(items, zone)
            .map(|item| item.rect)
            .reduce(|a, b| a.union(&b))
    }

    /// Step 2 of [`FocusZones::arrow`]: the best item in a base zone across the edge in `dir`.
    fn hand_off(&self, items: &[FocusItem], current: &FocusItem, dir: Dir) -> Option<FocusItem> {
        if !self.modals.is_empty() {
            return None;
        }
        let bounds = self.zone_bounds(items, current.zone)?;
        let across: Vec<Zone> = Zone::CYCLE
            .into_iter()
            .filter(|zone| *zone != current.zone)
            .filter(|zone| {
                self.zone_bounds(items, *zone)
                    .is_some_and(|other| lies_beyond(bounds, other, dir))
            })
            .collect();
        let candidates = self
            .navigable(items)
            .filter(|item| across.contains(&item.zone));
        let best = self.best_from(candidates, current, current.rect, dir)?;
        let remembered = self
            .remembered(best.zone)
            .and_then(|id| self.reachable(items).find(|item| &item.id == id))
            .filter(|item| score(current.rect, item.rect, dir).is_some())
            .cloned();
        Some(remembered.unwrap_or(best))
    }

    /// Step 3 of [`FocusZones::arrow`]: wrap to the far side of the zone in the same row/column.
    fn wrap(&self, items: &[FocusItem], current: &FocusItem, dir: Dir) -> Option<FocusItem> {
        let bounds = self.zone_bounds(items, current.zone)?;
        let origin = wrap_origin(current.rect, bounds, dir);
        let aligned = self
            .in_zone(items, current.zone)
            .filter(|item| overlaps_across(current.rect, item.rect, dir));
        self.best_from(aligned, current, origin, dir)
    }

    /// Home (`last == false`) or End: the first or last reachable item of the current zone.
    pub fn edge(&mut self, items: &[FocusItem], last: bool) -> Option<FocusId> {
        let zone = self.current(items).map_or(self.zone_hint, |item| item.zone);
        let mut in_zone = self.in_zone(items, zone);
        let item = if last { in_zone.last() } else { in_zone.next() }?.clone();
        Some(self.set(&item))
    }

    /// F6 (`forward`) or Shift+F6, and the gamepad's RB / LB: the next zone that has a
    /// reachable item, landing on its remembered item, else the current route's declared
    /// default, else its first one.
    ///
    /// With no modal open this cycles the base zones ([`Zone::CYCLE`]). While a modal is open
    /// it cycles the topmost modal's declared sections instead (the same move, one mechanism):
    /// a modal that declared no sections, or only one section with items, does nothing, so
    /// every other modal keeps the trap's old behaviour and focus never leaves the top scope.
    pub fn cycle_zone(&mut self, items: &[FocusItem], forward: bool) -> Option<FocusId> {
        if !self.modals.is_empty() {
            return self.cycle_modal_section(items, forward);
        }
        let cycle = Zone::CYCLE;
        let current = cycle.iter().position(|zone| *zone == self.zone_hint);
        for step in 1..=cycle.len() {
            let index = match current {
                Some(c) if forward => (c + step) % cycle.len(),
                Some(c) => (c + cycle.len() * 2 - step) % cycle.len(),
                None => step - 1,
            };
            if let Some(item) = self.landing(items, cycle[index]) {
                return Some(self.set(item));
            }
        }
        None
    }

    /// Switches the route.
    ///
    /// Focus moves to what the current zone remembered on the new route, or else to the new
    /// route's declared default for that zone. With neither (a first visit), the focused item is
    /// kept, which is the sidebar item that triggered the switch. The next [`FocusZones::sync`]
    /// validates either choice against the new route's items and falls back to the zone's first
    /// item.
    pub fn set_route(&mut self, route: impl Into<RouteKey>) {
        let route = route.into();
        if route == self.route {
            return;
        }
        self.route = route;
        let zone = self.zone_hint;
        if let Some(id) = self
            .remembered(zone)
            .or_else(|| self.default_for(zone))
            .cloned()
        {
            self.focused = Some(id);
        }
    }

    /// Opens a modal scope at `layer`. Focus is trapped in it until [`FocusZones::close_modal`];
    /// the next [`FocusZones::sync`] lands on its first item.
    pub fn open_modal(&mut self, zone: ModalZone, layer: u32) {
        self.open_modal_with(zone, layer, None);
    }

    /// Opens a modal scope like [`FocusZones::open_modal`], asking for `initial` to be focused
    /// first. The next [`FocusZones::sync`] keeps `initial` when it is reachable in the scope,
    /// and otherwise (absent, disabled or in another scope) falls back to the scope's first item.
    pub fn open_modal_with(&mut self, zone: ModalZone, layer: u32, initial: Option<FocusId>) {
        self.open_modal_with_sections(zone, layer, initial, &[]);
    }

    /// Opens a modal scope like [`FocusZones::open_modal_with`], declaring `sections` in
    /// cycling order for LB/RB (F6 / Shift+F6) to move between. An empty list keeps the old
    /// behaviour: zone cycling does nothing while the modal is open.
    pub fn open_modal_with_sections(
        &mut self,
        zone: ModalZone,
        layer: u32,
        initial: Option<FocusId>,
        sections: &[ModalSection],
    ) {
        let zone = zone.zone();
        self.modals.push(ModalScope {
            zone,
            layer,
            restore: self.focused.take(),
            restore_zone: self.zone_hint,
            sections: sections.to_vec(),
            memory: HashMap::new(),
            section_hint: None,
        });
        self.focused = initial;
        self.zone_hint = zone;
    }

    /// How many modal scopes are open.
    pub fn modal_depth(&self) -> usize {
        self.modals.len()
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
pub(crate) fn in_scope(scope: Option<(Zone, u32)>, item: &FocusItem) -> bool {
    if item.disabled {
        return false;
    }
    match scope {
        Some((zone, layer)) => item.zone == zone && item.layer == layer,
        None => !item.zone.is_modal(),
    }
}
