//! The card a sub-tab draws whose body a later issue ports: Classic has the tab,
//! the native UI does not have its body yet. The card keeps Classic's section
//! header (so the strip and the page read the same) and says so in the body,
//! naming the owner. It never fakes the body's content.
//!
//! Reused as is by the later issues: once a body is ported, its tab leaves
//! [`body_owner`] and this card is no longer drawn for it.

use crosshook_view_model::launch::options::LaunchSubTab;
use crosshook_widgets::theme::styles::TextRole;
use crosshook_widgets::theme::Theme;

use super::section::{text_line, Section};

/// The issue that ports `tab`'s body; `None` once the body is ported.
pub fn body_owner(tab: LaunchSubTab) -> Option<&'static str> {
    match tab {
        LaunchSubTab::Gamescope | LaunchSubTab::MangoHud | LaunchSubTab::Optimizations => {
            Some("M3-02 (YAN-891)")
        }
        LaunchSubTab::SteamOptions | LaunchSubTab::CommandArguments => Some("part 2 of YAN-885"),
        LaunchSubTab::Environment | LaunchSubTab::Offline => None,
    }
}

/// Classic's section header of `tab`'s body: its eyebrow and title.
fn section_title(tab: LaunchSubTab) -> (&'static str, &'static str) {
    match tab {
        LaunchSubTab::Gamescope => ("Gamescope", "Gamescope Configuration"),
        LaunchSubTab::MangoHud => ("MangoHud", "MangoHud Configuration"),
        LaunchSubTab::Optimizations => ("Optimizations", "Launch Optimizations"),
        LaunchSubTab::SteamOptions => ("Steam Options", "Steam Launch Options"),
        LaunchSubTab::CommandArguments => ("Command Arguments", "Launch Command Arguments"),
        LaunchSubTab::Environment => ("Environment", "Custom Environment Variables"),
        LaunchSubTab::Offline => ("Offline", "Offline Readiness"),
    }
}

/// What the tab holds in Classic.
fn summary(tab: LaunchSubTab) -> &'static str {
    match tab {
        LaunchSubTab::Gamescope => {
            "The gamescope session settings: resolution, frame rate, display and window options."
        }
        LaunchSubTab::MangoHud => {
            "The MangoHud overlay configuration and whether the overlay is shown."
        }
        LaunchSubTab::Optimizations => {
            "The launch optimization toggles, presets and the optimization catalog."
        }
        LaunchSubTab::SteamOptions => {
            "The Steam launch options line and the settings Steam launches use."
        }
        LaunchSubTab::CommandArguments => {
            "Curated and custom command arguments for the launch command."
        }
        LaunchSubTab::Environment | LaunchSubTab::Offline => "",
    }
}

/// Builds the card for `tab`, naming the issue that ports its body.
pub(super) fn build(
    tab: LaunchSubTab,
    chip: Option<gpui::AnyElement>,
    theme: &Theme,
) -> gpui::AnyElement {
    let (eyebrow, title) = section_title(tab);
    let owner = body_owner(tab).unwrap_or_default();
    Section::new("launch.options.unported", eyebrow, title)
        .actions(chip)
        .body(text_line(
            theme,
            TextRole::Heading,
            &format!("{} is not in the native preview yet", tab.label()),
        ))
        .body(text_line(theme, TextRole::Muted, summary(tab)))
        .body(text_line(
            theme,
            TextRole::Muted,
            &format!("Ported by {owner}."),
        ))
        .build(theme)
}
