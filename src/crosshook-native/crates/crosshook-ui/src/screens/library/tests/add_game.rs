//! The Add game controls: disabled seams until the shell gives the Library a callback, then
//! the toolbar's and the empty library's buttons call it. Import from Steam stays disabled
//! without a Steam import port (see `steam_import.rs` for the dialog).

use std::cell::Cell;
use std::rc::Rc;

use crosshook_widgets::focus::FocusId;
use gpui::{Entity, TestAppContext, VisualTestContext};

use super::{card, focus, library_backend, open_host, screen, shell_host, visible, Backend};
use crate::shell::Shell;
use crosshook_view_model::library::{LibraryFilter, LibraryIntent, LibraryViewMode};

const TOOLBAR: &str = "library.add-game";
const EMPTY: &str = "library.empty.add-game";

/// A Library whose Add game callback counts its calls.
fn with_callback(
    cx: &mut TestAppContext,
    backend: Backend,
) -> (Entity<Shell>, &mut VisualTestContext, Rc<Cell<u32>>) {
    let (mut host, _harness) = shell_host(backend, true);
    let calls = Rc::new(Cell::new(0));
    let counted = calls.clone();
    host.library.as_mut().expect("a library host").add_game =
        Some(Rc::new(move |_, _| counted.set(counted.get() + 1)));
    let (view, cx) = open_host(cx, host);
    (view, cx, calls)
}

fn focusable(view: &Entity<Shell>, cx: &mut VisualTestContext, id: &'static str) -> bool {
    view.update_in(cx, |shell, window, cx| {
        shell.focus_control(&FocusId::from(id), window, cx)
    })
}

#[gpui::test]
fn without_a_callback_add_game_and_import_are_disabled(cx: &mut TestAppContext) {
    let (host, _harness) = shell_host(library_backend(), true);
    let (view, cx) = open_host(cx, host);
    assert!(!focusable(&view, cx, TOOLBAR));
    assert!(!focusable(&view, cx, "library.import-steam"));
}

#[gpui::test]
fn the_toolbar_button_calls_the_callback_and_import_needs_a_port(cx: &mut TestAppContext) {
    let (view, cx, calls) = with_callback(cx, library_backend());
    focus(&view, cx, TOOLBAR);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(calls.get(), 1);
    assert!(
        !focusable(&view, cx, "library.import-steam"),
        "Import from Steam needs a Steam import port"
    );
}

#[gpui::test]
fn the_empty_library_button_calls_the_callback(cx: &mut TestAppContext) {
    let (view, cx, calls) = with_callback(cx, Backend::default());
    focus(&view, cx, EMPTY);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(calls.get(), 1);
    assert!(!focusable(&view, cx, "library.empty.import-steam"));
}

#[gpui::test]
fn a_created_profile_is_loaded_and_selected(cx: &mut TestAppContext) {
    let (host, harness) = shell_host(library_backend(), true);
    let (view, cx) = open_host(cx, host);
    let library = screen(&view, cx);
    assert_eq!(visible(&view, cx), ["alpha", "beta", "gamma"]);
    // The wizard saved a profile the Library has not read yet.
    harness
        .backend
        .borrow_mut()
        .cards
        .push(card("delta", "Delta Drift", ""));
    library.update_in(cx, |screen, window, cx| {
        screen.select_created("delta".into(), window, cx);
    });
    cx.run_until_parked();
    assert!(visible(&view, cx).contains(&"delta".to_owned()), "reloaded");
    let selected = library.read_with(cx, |s, _| s.view_model().selected().map(|c| c.name.clone()));
    assert_eq!(selected.as_deref(), Some("delta"));
}

/// A search or filter that would hide the new card is cleared, so the save shows its card.
#[gpui::test]
fn a_created_profile_clears_the_search_and_filter_that_would_hide_it(cx: &mut TestAppContext) {
    let (host, harness) = shell_host(library_backend(), true);
    let (view, cx) = open_host(cx, host);
    let library = screen(&view, cx);
    library.update_in(cx, |screen, window, cx| {
        screen
            .search
            .update(cx, |search, cx| search.set_value("alpha", window, cx));
        screen.send(LibraryIntent::SetQuery("alpha".into()), cx);
        screen.send(LibraryIntent::SetFilter(LibraryFilter::Installed), cx);
    });
    cx.run_until_parked();
    assert_eq!(visible(&view, cx), ["alpha"]);
    // No Steam App ID and no "alpha" in its name: hidden by both the filter and the search.
    harness
        .backend
        .borrow_mut()
        .cards
        .push(card("delta", "Delta Drift", ""));
    library.update_in(cx, |screen, window, cx| {
        screen.select_created("delta".into(), window, cx);
    });
    cx.run_until_parked();
    assert!(visible(&view, cx).contains(&"delta".to_owned()), "shown");
    library.read_with(cx, |screen, cx| {
        assert_eq!(screen.view_model().query(), "");
        assert_eq!(screen.view_model().filter(), LibraryFilter::All);
        assert_eq!(
            screen.search.read(cx).value().to_string(),
            "",
            "search box cleared"
        );
        let selected = screen.view_model().selected().map(|c| c.name.clone());
        assert_eq!(selected.as_deref(), Some("delta"));
    });
}

/// 80 cards (`game-00` ..), in the given mode.
fn long_library(mode: LibraryViewMode) -> Backend {
    Backend {
        cards: (0..80)
            .map(|index| {
                let name = format!("game-{index:02}");
                card(&name, &name, "")
            })
            .collect(),
        stored_mode: Some(mode),
        ..Backend::default()
    }
}

/// No explicit scroll is needed: the page puts the grid's or list's cursor on the selected card
/// every frame (`states.rs`), and moving the cursor scrolls it into view (`set_cursor`), so a
/// profile selected after a reload is revealed the way the context rail's pinned profiles are.
#[gpui::test]
fn a_created_profile_in_a_long_library_is_scrolled_into_view(cx: &mut TestAppContext) {
    for mode in [LibraryViewMode::List, LibraryViewMode::Grid] {
        let (host, harness) = shell_host(long_library(mode), true);
        let (view, cx) = open_host(cx, host);
        let library = screen(&view, cx);
        let scroll = |cx: &mut VisualTestContext| {
            library.read_with(cx, |screen, _| screen.navigation_viewport().scroll_y)
        };
        assert_eq!(scroll(cx), 0.0, "{mode:?}: starts at the top");
        // Sorts after every other card, so it is the last one, far below the first screen.
        harness
            .backend
            .borrow_mut()
            .cards
            .push(card("zz-created", "zz-created", ""));
        library.update_in(cx, |screen, window, cx| {
            screen.select_created("zz-created".into(), window, cx);
        });
        cx.run_until_parked();
        assert!(visible(&view, cx).contains(&"zz-created".to_owned()));
        assert!(
            scroll(cx) < -100.0,
            "{mode:?}: the created card is scrolled into view, not left at the top ({})",
            scroll(cx)
        );
    }
}
