//! Grid and list card actions. Pointer and keyboard/controller paths share the same menu.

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
    let (name, items, overlays) = {
        let screen = screen.read(cx);
        let Some(card) = screen.vm.visible_at(index) else {
            return;
        };
        let name = card.name.clone();
        let launch = screen.launch.is_some() && !screen.vm.is_running(&name);
        let crud = screen.crud.is_some()
            && screen
                .workspace
                .as_ref()
                .is_none_or(|view| view.read(cx).accepts_library_action());
        (
            name,
            menu_items(
                card.is_favorite,
                launch,
                screen.vm.favorites_available(),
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
    let _ = overlays.open_menu(
        anchor,
        items,
        move |action, window, cx| {
            if let Some(screen) = weak.upgrade() {
                activate(&screen, &name, action, window, cx);
            }
        },
        cx,
    );
}

fn menu_items(favorite: bool, launch: bool, favorites: bool, crud: bool) -> Vec<MenuItem> {
    let item = |id, label, enabled| {
        let item = MenuItem::action(id, label);
        if enabled {
            item
        } else {
            item.disabled()
        }
    };
    vec![
        item("launch", "Launch", launch),
        item("details", "Open details", true),
        item(
            "favorite",
            if favorite { "Unfavorite" } else { "Favorite" },
            favorites,
        ),
        item("rename", "Rename", crud),
        item("duplicate", "Duplicate", crud),
        MenuItem::separator(),
        item("delete", "Delete", crud).destructive(),
    ]
}

pub(super) fn launch(screen: &Entity<LibraryScreen>, name: &str, cx: &mut App) {
    let view = screen.read(cx);
    if !view.vm.is_running(name) {
        if let Some(launch) = view.launch.clone() {
            launch(name, cx);
        }
    }
}

fn activate(
    screen: &Entity<LibraryScreen>,
    name: &str,
    action: &str,
    window: &mut Window,
    cx: &mut App,
) {
    if screen.read(cx).vm.profile(name).is_none() {
        return;
    }
    match action {
        "launch" => launch(screen, name, cx),
        "details" => super::open_detail(screen, name, DetailTab::Overview, window, cx),
        "favorite" => screen.update(cx, |s, cx| {
            s.send(LibraryIntent::ToggleFavorite(name.into()), cx);
        }),
        "rename" => crud(screen, name, ProfileAction::Rename, window, cx),
        "duplicate" => crud(screen, name, ProfileAction::Duplicate, window, cx),
        "delete" => crud(screen, name, ProfileAction::Delete, window, cx),
        _ => {}
    }
}

fn crud(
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

    #[test]
    fn menu_order_and_disabled_rules() {
        let items = menu_items(true, false, false, true);
        let rows: Vec<_> = items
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
            .collect();
        assert_eq!(
            rows,
            [
                ("Launch", true, false),
                ("Open details", false, false),
                ("Unfavorite", true, false),
                ("Rename", false, false),
                ("Duplicate", false, false),
                ("Delete", false, true),
            ]
        );
        assert_eq!(items[5], MenuItem::Separator);
    }
}
