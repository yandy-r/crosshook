//! Grid and list card actions. Pointer and keyboard/controller paths share the same menu.
//!
//! Launch is the card's Launch button (Classic `LibraryPage.tsx` `handleLaunch`): it opens
//! Hero Detail on the launch-options tab, and nothing starts until Launch Game is pressed
//! there. The Library page has no way to start a game itself.

use crosshook_view_model::library::LibraryIntent;
use crosshook_widgets::overlay::{AnchorTarget, MenuItem};
use crosshook_widgets::r#virtual::VirtualListState;
use gpui::{App, Entity, Window};

use super::{DetailTab, LibraryScreen};
use crate::screens::profiles::workspace::{ProfileAction, WorkspaceEvent};

pub(super) fn open(
    screen: &Entity<LibraryScreen>,
    list: &VirtualListState,
    index: usize,
    anchor: AnchorTarget,
    cx: &mut App,
) {
    let (name, menu_label, items, overlays) = {
        let screen = screen.read(cx);
        let Some(card) = screen.vm.visible_at(index) else {
            return;
        };
        let name = card.name.clone();
        let menu_label = format!("{} actions", super::card::display_name(card));
        let crud = screen.crud.is_some()
            && screen
                .workspace
                .as_ref()
                .is_none_or(|view| view.read(cx).accepts_library_action());
        let collections = screen
            .collections
            .as_ref()
            .is_some_and(|port| port.available());
        (
            name,
            menu_label,
            menu_items(
                card.is_favorite,
                screen.vm.favorites_available(),
                collections,
                crud,
            ),
            screen.overlays.clone(),
        )
    };
    if overlays.depth(cx) > 0 {
        return;
    }
    list.set_cursor(Some(index));
    screen.update(cx, |screen, cx| {
        screen.send(LibraryIntent::Select(Some(name.clone())), cx);
    });
    let weak = screen.downgrade();
    let _ = overlays.open_menu_named(
        anchor,
        menu_label,
        items,
        move |action, window, cx| {
            if let Some(screen) = weak.upgrade() {
                activate(&screen, &name, action, anchor, window, cx);
            }
        },
        cx,
    );
}

fn menu_items(favorite: bool, favorites: bool, collections: bool, crud: bool) -> Vec<MenuItem> {
    let item = |id, label, enabled| {
        let item = MenuItem::action(id, label);
        if enabled {
            item
        } else {
            item.disabled()
        }
    };
    vec![
        item("launch", "Launch", true),
        item("details", "Open details", true),
        item(
            "favorite",
            if favorite { "Unfavorite" } else { "Favorite" },
            favorites,
        ),
        item("collections", "Add to collection…", collections),
        item("rename", "Rename", crud),
        item("duplicate", "Duplicate", crud),
        MenuItem::separator(),
        item("delete", "Delete", crud).destructive(),
    ]
}

fn activate(
    screen: &Entity<LibraryScreen>,
    name: &str,
    action: &str,
    anchor: AnchorTarget,
    window: &mut Window,
    cx: &mut App,
) {
    if screen.read(cx).vm.profile(name).is_none() {
        return;
    }
    match action {
        "launch" => super::open_detail(screen, name, DetailTab::LaunchOptions, window, cx),
        "details" => super::open_detail(screen, name, DetailTab::Overview, window, cx),
        "favorite" => screen.update(cx, |s, cx| {
            s.send(LibraryIntent::ToggleFavorite(name.into()), cx);
        }),
        "collections" => super::collections::open(screen, name, anchor, cx),
        "rename" => crud(screen, name, ProfileAction::Rename, window, cx),
        "duplicate" => crud(screen, name, ProfileAction::Duplicate, window, cx),
        "delete" => crud(screen, name, ProfileAction::Delete, window, cx),
        _ => {}
    }
}

pub(super) fn crud(
    screen: &Entity<LibraryScreen>,
    name: &str,
    action: ProfileAction,
    window: &mut Window,
    cx: &mut App,
) {
    let view = screen.read(cx);
    let workspace = match view.workspace.clone() {
        Some(workspace) => workspace,
        None => {
            let Some(factory) = view.crud.clone() else {
                return;
            };
            let overlays = view.overlays.clone();
            let workspace = factory(overlays, window, cx);
            screen.update(cx, |view, cx| {
                // The workspace isn't mounted here, but its dialogs render in the shell.
                cx.observe(&workspace, |_, _, cx| cx.notify()).detach();
                cx.subscribe(&workspace, |view, _, event, cx| {
                    let (source, destination) = match event {
                        WorkspaceEvent::Renamed { from, to } => (from, Some(to)),
                        WorkspaceEvent::Duplicated { source, copy } => (source, Some(copy)),
                        WorkspaceEvent::Deleted { name, next } => (name, next.as_ref()),
                        WorkspaceEvent::ToggleFavorite(_) => return,
                    };
                    // The user may have selected another game before the write finished.
                    if view.vm.selected_name() == Some(source) {
                        view.send(LibraryIntent::Select(destination.cloned()), cx);
                    }
                })
                .detach();
                view.workspace = Some(workspace.clone());
            });
            workspace
        }
    };
    workspace.update(cx, |view, cx| {
        view.request_for_profile(name.to_owned(), action, cx);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(items: &[MenuItem]) -> Vec<(&str, bool, bool)> {
        items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action {
                    label,
                    disabled,
                    destructive,
                    ..
                } => Some((label.as_ref(), *disabled, *destructive)),
                MenuItem::Separator => None,
            })
            .collect()
    }

    #[test]
    fn launch_and_details_are_always_enabled_and_the_rest_follow_the_stores() {
        // Launch opens the launch-options tab like the card's button, so it needs no launch
        // host and a running game is no reason to disable it (Classic `handleLaunch`).
        let items = menu_items(true, false, true, true);
        assert_eq!(
            rows(&items),
            [
                ("Launch", false, false),
                ("Open details", false, false),
                ("Unfavorite", true, false),
                ("Add to collection…", false, false),
                ("Rename", false, false),
                ("Duplicate", false, false),
                ("Delete", false, true),
            ]
        );
        assert_eq!(items[6], MenuItem::Separator);
        assert_eq!(
            rows(&menu_items(false, true, false, false)),
            [
                ("Launch", false, false),
                ("Open details", false, false),
                ("Favorite", false, false),
                ("Add to collection…", true, false),
                ("Rename", true, false),
                ("Duplicate", true, false),
                ("Delete", true, true),
            ]
        );
    }
}
