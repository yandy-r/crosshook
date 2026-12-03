//! Section cycling inside a sectioned modal (YAN-2820): the modal half of
//! [`FocusZones::cycle_zone`].

use super::super::item::{FocusId, FocusItem, ModalSection};
use super::FocusZones;

impl FocusZones {
    pub(super) fn in_section<'a>(
        &self,
        items: &'a [FocusItem],
        section: &ModalSection,
    ) -> impl Iterator<Item = &'a FocusItem> + 'a {
        let section = section.clone();
        self.navigable(items)
            .filter(move |item| item.section.as_ref() == Some(&section))
    }

    /// Where focus lands when it enters `section` of the topmost modal: the section's
    /// remembered item, then its first reachable one.
    pub(super) fn section_landing<'a>(
        &self,
        items: &'a [FocusItem],
        section: &ModalSection,
    ) -> Option<&'a FocusItem> {
        self.modal_remembered(section)
            .and_then(|id| self.in_section(items, section).find(|item| &item.id == id))
            .or_else(|| self.in_section(items, section).next())
    }

    /// The next declared section of the topmost modal that has a reachable item, wrapping,
    /// landing on its remembered item else its first. Sections with nothing reachable (an
    /// empty stage, a disabled Skip button) are skipped, like empty base zones.
    pub(super) fn cycle_modal_section(
        &mut self,
        items: &[FocusItem],
        forward: bool,
    ) -> Option<FocusId> {
        let sections = self.modal_sections().to_vec();
        if sections.len() < 2 {
            return None;
        }
        let available: Vec<ModalSection> = sections
            .iter()
            .filter(|section| self.in_section(items, section).next().is_some())
            .cloned()
            .collect();
        if available.len() < 2 {
            return None;
        }
        let current = self
            .current(items)
            .and_then(|item| item.section.clone())
            .or_else(|| self.modal_section().cloned());
        let start = current
            .as_ref()
            .and_then(|section| available.iter().position(|s| s == section));
        for step in 1..=available.len() {
            let index = match start {
                Some(c) if forward => (c + step) % available.len(),
                Some(c) => (c + available.len() * 2 - step) % available.len(),
                None if forward => step - 1,
                None => available.len() - step,
            };
            if let Some(item) = self.section_landing(items, &available[index]).cloned() {
                return Some(self.set(&item));
            }
        }
        None
    }
}
