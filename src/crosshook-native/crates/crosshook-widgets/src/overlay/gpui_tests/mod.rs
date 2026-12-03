//! `#[gpui::test]` suites of the overlay layer: a shell view with a [`crate::focus::FocusLayer`]
//! and an [`crate::overlay::Overlays`] on a headless `TestAppContext`, driven by real keystrokes
//! through the real keymap, the fake executor clock and a [`gpui::VisualTestContext`] for the
//! mouse. The shared shell and helpers live in [`harness`]; each suite has its own file.

pub(crate) mod harness;

mod dialog;
mod layering;
mod listbox;
mod menus;
mod modal;
mod motion;
mod popovers;
mod toasts;
mod tooltip;
