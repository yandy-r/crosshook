//! Prefix search for enabled menu items, with no timer while the menu is idle.

use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

use gpui::{App, FocusHandle, KeyDownEvent, Window};

const RESET_AFTER: Duration = Duration::from_millis(500);

#[derive(Default)]
pub(super) struct Search {
    prefix: String,
    last_key: Option<Instant>,
}

pub(super) fn focus_match(
    search: &RefCell<Search>,
    targets: &[(String, FocusHandle)],
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let keys = &event.keystroke;
    let mods = keys.modifiers;
    if mods.control || mods.alt || mods.platform || mods.function {
        return;
    }
    let key = keys.key_char.as_deref().unwrap_or(&keys.key);
    let mut chars = key.chars();
    let Some(first) = chars.next() else { return };
    if first.is_whitespace() || first.is_control() || chars.next().is_some() {
        return;
    }
    let now = cx.background_executor().now();
    let key = key.to_lowercase();
    let mut search = search.borrow_mut();
    if search
        .last_key
        .is_none_or(|last| now.duration_since(last) >= RESET_AFTER)
        || search.prefix == key
    {
        search.prefix.clear();
    }
    search.last_key = Some(now);
    search.prefix.push_str(&key);
    let focused = targets
        .iter()
        .position(|(_, handle)| handle.is_focused(window));
    let start = match (focused, search.prefix == key) {
        (Some(index), true) => index + 1,
        (Some(index), false) => index,
        (None, _) => 0,
    };
    let find = |prefix: &str| {
        targets
            .iter()
            .cycle()
            .skip(start)
            .take(targets.len())
            .find(|(label, _)| label.starts_with(prefix))
    };
    let matched = find(&search.prefix).or_else(|| {
        search.prefix = key;
        find(&search.prefix)
    });
    if let Some((_, handle)) = matched {
        handle.focus(window, cx);
    }
    cx.stop_propagation();
}
