//! [`Disclosure`]: whether one collapsible section is open, kept by its owner between frames.
//!
//! Plain data with Classic's two open rules (`CollapsibleSection.tsx` and its callers):
//!
//! - [`Disclosure::latched`]: `defaultOpen`. The default is read once, when the owner first draws
//!   its panel with data, and the user's toggles win from then on. Classic mounts a nested
//!   section with its panel even while the parent is closed, so an owner reads a nested
//!   section's default outside the parent's body closure, not inside it.
//! - [`Disclosure::following`]: a controlled section that follows a value (the gamescope body
//!   follows "enabled"). A user toggle overrides it until the followed value changes.
//!
//! Runtime-only, as in Classic (React state); never persisted.

/// Whether one collapsible section is open: the user's choice once made, else the rule's default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Disclosure {
    /// The latched default or the user's last toggle.
    open: Option<bool>,
    /// The value [`Disclosure::following`] last saw.
    followed: Option<bool>,
}

impl Disclosure {
    /// A section that has not been drawn yet.
    pub const fn new() -> Self {
        Self {
            open: None,
            followed: None,
        }
    }

    /// Classic's `defaultOpen`: `default` the first time, then whatever it was left at. Call it
    /// only once the section's data is loaded, or the default of an empty record sticks.
    pub fn latched(&mut self, default: bool) -> bool {
        *self.open.get_or_insert(default)
    }

    /// Open while `value` is set, unless the user toggled it since `value` last changed.
    pub fn following(&mut self, value: bool) -> bool {
        if self.followed != Some(value) {
            self.followed = Some(value);
            self.open = None;
        }
        self.open.unwrap_or(value)
    }

    /// The user toggled the section to `open`.
    pub fn set(&mut self, open: bool) {
        self.open = Some(open);
    }

    /// Forgets everything (another profile is shown), so the next draw reads the default again.
    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

#[cfg(test)]
mod tests {
    use super::Disclosure;

    #[test]
    fn latched_reads_the_default_once_and_then_keeps_the_users_choice() {
        let mut d = Disclosure::new();
        assert!(d.latched(true));
        assert!(d.latched(false), "the default is read once, as at mount");
        d.set(false);
        assert!(!d.latched(true));
        d.reset();
        assert!(!d.latched(false), "a reset reads the default again");
    }

    #[test]
    fn following_tracks_the_value_until_the_user_overrides_it() {
        let mut d = Disclosure::new();
        assert!(!d.following(false));
        assert!(d.following(true), "opens when the value turns on");
        d.set(false);
        assert!(!d.following(true), "the user's collapse wins");
        assert!(
            !d.following(false),
            "the value changed: back to following it"
        );
        assert!(d.following(true));
        // The user opens it while the value is off; the value flipping on and off again follows.
        assert!(!d.following(false));
        d.set(true);
        assert!(d.following(false), "the user's open wins");
        assert!(d.following(true));
        assert!(!d.following(false));
    }
}
