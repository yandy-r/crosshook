//! The per-frame list of focusables, filled by the [`super::Focusable`] prepaint probes.

use std::cell::{Ref, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use super::item::{FocusId, FocusItem};

#[derive(Default)]
pub(crate) struct Frame {
    /// In registration order, which is the Tab order.
    pub(crate) items: Vec<FocusItem>,
    index: HashMap<FocusId, usize>,
}

impl Frame {
    pub(crate) fn contains(&self, id: &FocusId) -> bool {
        self.index.contains_key(id)
    }

    pub(crate) fn get(&self, id: &FocusId) -> Option<&FocusItem> {
        self.index.get(id).map(|&i| &self.items[i])
    }
}

/// Shared between the [`super::FocusLayer`] and the probes of the frame being drawn.
#[derive(Clone, Default)]
pub(crate) struct Registry(Rc<RefCell<Frame>>);

impl Registry {
    /// Registers `item`. A control drawn twice in one frame keeps its first Tab position and its
    /// last bounds.
    pub(crate) fn push(&self, item: FocusItem) {
        let mut frame = self.0.borrow_mut();
        match frame.index.get(&item.id) {
            Some(&i) => frame.items[i] = item,
            None => {
                let i = frame.items.len();
                frame.index.insert(item.id.clone(), i);
                frame.items.push(item);
            }
        }
    }

    pub(crate) fn frame(&self) -> Ref<'_, Frame> {
        self.0.borrow()
    }

    /// Empties the registry for the next frame, keeping its allocations.
    pub(crate) fn clear(&self) {
        let mut frame = self.0.borrow_mut();
        frame.items.clear();
        frame.index.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus::{A11y, Rect, Role, Zone};

    fn item(id: &'static str, x: f32) -> FocusItem {
        FocusItem::new(
            id,
            Zone::Content,
            Rect::new(x, 0.0, 10.0, 10.0),
            A11y::new(Role::Button, id),
        )
    }

    #[test]
    fn a_repeated_id_keeps_its_position_and_takes_the_last_bounds() {
        let registry = Registry::default();
        registry.push(item("a", 0.0));
        registry.push(item("b", 10.0));
        registry.push(item("a", 50.0));
        let frame = registry.frame();
        let ids: Vec<&str> = frame.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(frame.get(&"a".into()).unwrap().rect.x, 50.0);
        drop(frame);
        registry.clear();
        assert!(!registry.frame().contains(&"a".into()));
    }
}
