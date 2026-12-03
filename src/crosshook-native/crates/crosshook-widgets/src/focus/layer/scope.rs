//! Drawing a page's controls inside a modal: [`FocusLayer::with_modal_scope`] and the modal
//! section a group of them belongs to ([`FocusLayer::with_modal_section`]).

use super::{FocusLayer, ModalSection, ModalZone, Zone};

impl FocusLayer {
    /// Runs `draw` with every [`Zone::Content`] control built through this layer registered in
    /// the modal scope `(zone, layer)` instead, so a view written for a page (the profile
    /// editor's form) can be drawn inside a modal and stay reachable under its focus trap.
    /// Controls that name a modal zone themselves, and every other base zone, are unaffected.
    /// The scope ends when `draw` returns.
    pub fn with_modal_scope<R>(
        &mut self,
        zone: ModalZone,
        layer: u32,
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let outer = self.modal_scope.replace((zone.zone(), layer));
        let drawn = draw(self);
        self.modal_scope = outer;
        drawn
    }

    /// The zone and modal layer a control asking for `(zone, layer)` registers in.
    pub(in crate::focus) fn scoped(&self, zone: Zone, layer: u32) -> (Zone, u32) {
        match self.modal_scope {
            Some(scope) if zone == Zone::Content => scope,
            _ => (zone, layer),
        }
    }

    /// Runs `draw` with every control built through this layer registered in modal section
    /// `section`, so a modal that declared sections can tag its header, body and footer groups
    /// without each control naming its section. A section a control names itself wins. The
    /// section ends when `draw` returns; nesting restores the outer one.
    pub fn with_modal_section<R>(
        &mut self,
        section: impl Into<ModalSection>,
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let outer = self.modal_section.replace(section.into());
        let drawn = draw(self);
        self.modal_section = outer;
        drawn
    }

    /// The modal section a control registers in: its own when it named one, else the ambient
    /// one from [`FocusLayer::with_modal_section`].
    pub(in crate::focus) fn scoped_section(
        &self,
        own: Option<ModalSection>,
    ) -> Option<ModalSection> {
        own.or_else(|| self.modal_section.clone())
    }
}
