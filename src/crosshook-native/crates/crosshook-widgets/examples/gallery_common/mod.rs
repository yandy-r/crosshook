//! Helpers shared by interactive widget galleries.

use crosshook_widgets::focus::{FocusId, FocusLayer};

pub fn print_focus(focus: &FocusLayer, previous: &mut Option<FocusId>) {
    let focused = focus.zones().focused();
    if focused != previous.as_ref() {
        if let Some(id) = focused {
            println!("focus {id}");
        }
        *previous = focused.cloned();
    }
}
