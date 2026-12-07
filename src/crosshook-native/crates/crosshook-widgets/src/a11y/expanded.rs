//! Speaks a disclosure's new state when it is toggled (YAN-3231).
//!
//! Widgets set the expanded state on a disclosure's AccessKit node (a
//! collapsible header, a "details" button), but `accesskit_atspi_common`, the
//! AT-SPI adapter gpui uses on Linux, maps no expanded state: a screen reader
//! reads neither "expanded" nor "collapsed" and says nothing on a toggle. Until
//! the adapter maps it, an activated control that reports an expanded state
//! speaks "<name> expanded" or "<name> collapsed" through the window's
//! [`Announcer`], politely. A combo box is left out (opening its list moves
//! focus into the list, which the screen reader reads itself), and so is a
//! control whose name changes with its state ([`crate::focus::A11y::names_its_state`]).
//!
//! The announcer is an app global the shell installs with
//! [`install_expanded_announcer`]; without it nothing is spoken.

use gpui::{App, Global};

use super::Announcer;

/// The announcer toggles speak through.
struct ExpandedAnnouncer(Announcer);

impl Global for ExpandedAnnouncer {}

/// Makes toggles of expandable controls, and the descriptions of text fields
/// that take focus (`TextInput::description` and friends), speak through
/// `announcer` (the main window's).
pub fn install_expanded_announcer(announcer: &Announcer, cx: &mut App) {
    cx.set_global(ExpandedAnnouncer(announcer.clone()));
}

/// The installed announcer, if any.
pub(crate) fn installed(cx: &App) -> Option<Announcer> {
    cx.try_global::<ExpandedAnnouncer>().map(|g| g.0.clone())
}

/// What a toggle of `label` to `expanded` says.
pub(crate) fn message(label: &str, expanded: bool) -> String {
    let state = if expanded { "expanded" } else { "collapsed" };
    format!("{label} {state}")
}

/// Speaks that `label` is now `expanded` (or collapsed), if an announcer is
/// installed.
pub(crate) fn announce_toggle(label: &str, expanded: bool, cx: &mut App) {
    let Some(announcer) = installed(cx) else {
        return;
    };
    announcer.polite(&message(label, expanded), cx);
}

#[cfg(test)]
mod tests {
    use super::message;

    #[test]
    fn the_message_names_the_control_and_its_new_state() {
        assert_eq!(
            message("Pipeline details", true),
            "Pipeline details expanded"
        );
        assert_eq!(message("Advanced", false), "Advanced collapsed");
    }
}
