//! [`NavHistory`]: in-app back and forward history. Runtime-only; it resets on restart.

use std::collections::VecDeque;

/// Most entries each stack keeps; the oldest is dropped past it.
pub const HISTORY_CAP: usize = 50;

/// The current location plus bounded back and forward stacks.
///
/// - A navigation to a new location pushes the current one onto the back stack and clears the
///   forward stack. Navigating to the current location records nothing.
/// - [`NavHistory::back`] and [`NavHistory::forward`] move one step and return the new current
///   location, or `None` at the end of a stack.
#[derive(Debug, Clone)]
pub struct NavHistory<T> {
    current: T,
    back: VecDeque<T>,
    forward: VecDeque<T>,
}

impl<T: Clone + PartialEq> NavHistory<T> {
    /// A history at `start` with nothing to go back or forward to.
    pub fn new(start: T) -> Self {
        Self {
            current: start,
            back: VecDeque::new(),
            forward: VecDeque::new(),
        }
    }

    pub fn current(&self) -> &T {
        &self.current
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Entries on the back stack.
    pub fn back_len(&self) -> usize {
        self.back.len()
    }

    /// Entries on the forward stack.
    pub fn forward_len(&self) -> usize {
        self.forward.len()
    }

    /// Records a user navigation to `to`. Returns whether the location changed.
    pub fn navigate(&mut self, to: T) -> bool {
        if to == self.current {
            return false;
        }
        let from = std::mem::replace(&mut self.current, to);
        push_capped(&mut self.back, from);
        self.forward.clear();
        true
    }

    /// Steps back. Returns the new current location.
    pub fn back(&mut self) -> Option<&T> {
        let to = self.back.pop_back()?;
        let from = std::mem::replace(&mut self.current, to);
        push_capped(&mut self.forward, from);
        Some(&self.current)
    }

    /// Steps forward. Returns the new current location.
    pub fn forward(&mut self) -> Option<&T> {
        let to = self.forward.pop_back()?;
        let from = std::mem::replace(&mut self.current, to);
        push_capped(&mut self.back, from);
        Some(&self.current)
    }
}

fn push_capped<T>(stack: &mut VecDeque<T>, entry: T) {
    if stack.len() == HISTORY_CAP {
        stack.pop_front();
    }
    stack.push_back(entry);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_and_forward_retrace_navigation() {
        let mut history = NavHistory::new(0);
        assert!(history.navigate(1));
        assert!(history.navigate(2));
        assert_eq!(history.back(), Some(&1));
        assert_eq!(history.back(), Some(&0));
        assert_eq!(history.back(), None);
        assert_eq!(history.forward(), Some(&1));
        assert_eq!(history.forward(), Some(&2));
        assert_eq!(history.forward(), None);
        assert_eq!(history.current(), &2);
    }

    #[test]
    fn navigating_to_the_current_location_records_nothing() {
        let mut history = NavHistory::new(0);
        assert!(!history.navigate(0));
        assert!(!history.can_go_back());
    }

    #[test]
    fn a_new_navigation_clears_the_forward_stack() {
        let mut history = NavHistory::new(0);
        history.navigate(1);
        history.back();
        assert!(history.can_go_forward());
        history.navigate(2);
        assert!(!history.can_go_forward());
        assert_eq!(history.back(), Some(&0));
    }

    #[test]
    fn both_stacks_are_capped_and_drop_the_oldest_entry() {
        let mut history = NavHistory::new(0);
        for n in 1..=HISTORY_CAP + 10 {
            history.navigate(n);
        }
        assert_eq!(history.back_len(), HISTORY_CAP);
        let mut steps = 0;
        while history.back().is_some() {
            steps += 1;
        }
        assert_eq!(steps, HISTORY_CAP);
        // The oldest reachable entry is the one just inside the cap.
        assert_eq!(history.current(), &10);
        assert_eq!(history.forward_len(), HISTORY_CAP);
    }
}
