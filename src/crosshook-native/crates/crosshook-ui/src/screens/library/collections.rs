//! The card menu's Add to collection (Classic `CollectionAssignMenu.tsx`, YAN-2722).
//!
//! Choosing it reads the collections and the game's memberships through the host's
//! [`CollectionsPort`] and opens a second menu at the same anchor: one row per collection
//! (“Add to …” or “Remove from …”, a check on those the game is in), a divider and New
//! collection…. A row toggles that one membership and the menu closes, returning focus to the
//! card, as every menu does; the toast says what changed. Grid and list share this path.

use crosshook_view_model::library::collections::{collection_choices, CollectionChoice};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::overlay::{AnchorTarget, MenuItem, ToastSpec};
use crosshook_widgets::text::one_line;
use gpui::{App, Entity, Window};

use super::LibraryScreen;
use crate::bridge::call;

/// Menu id of New collection….
pub(super) const NEW_COLLECTION: &str = "collection:new";
/// Prefix of a collection row's menu id; the collection id follows.
const CHOICE_PREFIX: &str = "collection:";

/// The rows of the assignment menu.
/// `hidden` collections did not fit; a disabled row says so.
pub(super) fn menu_items(choices: &[CollectionChoice], hidden: usize) -> Vec<MenuItem> {
    let mut items: Vec<MenuItem> = choices
        .iter()
        .map(|choice| {
            let item = MenuItem::action(format!("{CHOICE_PREFIX}{}", choice.id), choice.label());
            if choice.member {
                item.icon(Icon::Check)
            } else {
                item
            }
        })
        .collect();
    if hidden > 0 {
        items.push(
            MenuItem::action("collection:hidden", format!("{hidden} more not shown")).disabled(),
        );
    }
    if !items.is_empty() {
        items.push(MenuItem::separator());
    }
    items.push(MenuItem::action(NEW_COLLECTION, "New collection…"));
    items
}

/// Reads the collections for `name` and opens the assignment menu at `anchor`.
pub(super) fn open(screen: &Entity<LibraryScreen>, name: &str, anchor: AnchorTarget, cx: &mut App) {
    let Some(port) = screen.read(cx).collections.clone() else {
        return;
    };
    let name = name.to_owned();
    let read = port.assignment(name.clone());
    screen.update(cx, |_, cx| {
        call(cx, read, move |view: &mut LibraryScreen, result, cx| {
            let (all, member_of) = match result {
                Ok(read) => read,
                Err(error) => {
                    toast_failure(view, "Collections not loaded", &error.message, cx);
                    return;
                }
            };
            // The game went away or another overlay opened while the read ran.
            if view.vm.profile(&name).is_none() || view.overlays.depth(cx) > 0 {
                return;
            }
            let choices = collection_choices(&all, &member_of);
            let hidden = all.len() - choices.len();
            let weak = cx.weak_entity();
            let overlays = view.overlays.clone();
            let _ = overlays.open_menu(
                anchor,
                menu_items(&choices, hidden),
                move |action, window, cx| {
                    if let Some(screen) = weak.upgrade() {
                        choose(&screen, &name, &choices, &all, action, window, cx);
                    }
                },
                cx,
            );
        })
        .detach();
    });
}

fn choose(
    screen: &Entity<LibraryScreen>,
    name: &str,
    choices: &[CollectionChoice],
    all: &[crosshook_view_model::library::collections::CollectionSummary],
    action: &str,
    window: &mut Window,
    cx: &mut App,
) {
    if action == NEW_COLLECTION {
        super::new_collection::open(screen, name, all.to_vec(), window, cx);
        return;
    }
    let Some(choice) = action
        .strip_prefix(CHOICE_PREFIX)
        .and_then(|id| choices.iter().find(|choice| choice.id == id))
    else {
        return;
    };
    set_member(
        screen,
        name,
        choice.id.clone(),
        &choice.name,
        !choice.member,
        false,
        cx,
    );
}

/// Adds `name` to (or removes it from) the collection and toasts the outcome. `created` marks
/// the add right after New collection…, so a failure says the collection exists.
#[allow(clippy::too_many_arguments)] // A builder would only rename these.
pub(super) fn set_member(
    screen: &Entity<LibraryScreen>,
    name: &str,
    collection_id: String,
    collection: &str,
    member: bool,
    created: bool,
    cx: &mut App,
) {
    let Some(port) = screen.read(cx).collections.clone() else {
        return;
    };
    let write = port.set_member(collection_id, name.to_owned(), member);
    let (game, collection) = (one_line(name, 80), one_line(collection, 80));
    screen.update(cx, |_, cx| {
        call(
            cx,
            write,
            move |view: &mut LibraryScreen, result, cx| match result {
                Ok(()) => {
                    view.note_collection_mutation();
                    cx.notify();
                    let title = if member {
                        format!("Added ‘{game}’ to ‘{collection}’")
                    } else {
                        format!("Removed ‘{game}’ from ‘{collection}’")
                    };
                    view.overlays.toast(ToastSpec::success(title), cx);
                }
                Err(error) if created => toast_failure(
                    view,
                    &format!("Created ‘{collection}’, but ‘{game}’ was not added"),
                    &error.message,
                    cx,
                ),
                Err(error) => toast_failure(view, "Collection not updated", &error.message, cx),
            },
        )
        .detach();
    });
}

/// A warning toast with the service's (sanitized) message on one line.
pub(super) fn toast_failure(
    view: &LibraryScreen,
    title: &str,
    message: &str,
    cx: &mut gpui::Context<LibraryScreen>,
) {
    let mut spec = ToastSpec::warning(title.to_owned());
    spec.body = Some(one_line(message, 200));
    view.overlays.toast(spec, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(items: &[MenuItem]) -> Vec<(String, bool)> {
        items
            .iter()
            .map(|item| match item {
                MenuItem::Action { label, icon, .. } => (label.to_string(), icon.is_some()),
                MenuItem::Separator => ("---".into(), false),
            })
            .collect()
    }

    #[test]
    fn members_are_checked_and_new_collection_follows_a_divider() {
        let choices = [
            CollectionChoice {
                id: "a".into(),
                name: "RPGs".into(),
                member: true,
            },
            CollectionChoice {
                id: "b".into(),
                name: "Co-op".into(),
                member: false,
            },
        ];
        assert_eq!(
            rows(&menu_items(&choices, 0)),
            [
                ("Remove from RPGs".into(), true),
                ("Add to Co-op".into(), false),
                ("---".into(), false),
                ("New collection…".into(), false),
            ]
        );
    }

    #[test]
    fn collections_past_the_cap_are_counted_in_a_disabled_row() {
        let choices = [CollectionChoice {
            id: "a".into(),
            name: "RPGs".into(),
            member: false,
        }];
        let items = menu_items(&choices, 3);
        assert_eq!(rows(&items)[1], ("3 more not shown".into(), false),);
        assert!(matches!(items[1], MenuItem::Action { disabled: true, .. }));
    }

    #[test]
    fn without_collections_only_new_collection_is_offered() {
        assert_eq!(
            rows(&menu_items(&[], 0)),
            [("New collection…".into(), false)]
        );
    }
}
