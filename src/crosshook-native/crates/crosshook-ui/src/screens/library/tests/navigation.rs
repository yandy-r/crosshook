use super::*;
use crate::shell::Route;

#[gpui::test]
fn history_restores_library_selection_and_scroll_from_each_visit(cx: &mut TestAppContext) {
    let backend = Backend {
        cards: (0..80)
            .map(|index| {
                let name = format!("game-{index:02}");
                card(&name, &name, "")
            })
            .collect(),
        stored_mode: Some(LibraryViewMode::List),
        ..Backend::default()
    };
    let (view, cx, _) = open(cx, backend, true);
    let library = screen(&view, cx);

    let select_and_scroll = |cx: &mut VisualTestContext, name: &str, delta| {
        library.update(cx, |screen, cx| {
            screen.send(LibraryIntent::Select(Some(name.into())), cx);
        });
        cx.run_until_parked();
        library.update(cx, |screen, cx| {
            screen.list_state().scroll_by(px(delta));
            cx.notify();
        });
        cx.run_until_parked();
        library.read_with(cx, |screen, _| screen.navigation_viewport())
    };
    let first = select_and_scroll(cx, "game-02", 440.0);
    assert!(first.scroll_y < -100.0);

    view.update_in(cx, |shell, window, cx| {
        shell.navigate(Route::Settings, window, cx);
        shell.navigate(Route::Library, window, cx);
    });
    cx.run_until_parked();

    let second = select_and_scroll(cx, "game-12", 550.0);
    assert_ne!(first, second);
    view.update_in(cx, |shell, window, cx| {
        shell.go_back(window, cx);
        shell.go_back(window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        library.read_with(cx, |screen, _| screen.navigation_viewport()),
        first
    );
    view.update_in(cx, |shell, window, cx| {
        shell.go_forward(window, cx);
        shell.go_forward(window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        library.read_with(cx, |screen, _| screen.navigation_viewport()),
        second
    );
}

fn library_filter(view: &Entity<Shell>, cx: &mut VisualTestContext) -> LibraryFilter {
    screen(view, cx).read_with(cx, |s, _| s.view_model().filter())
}

#[gpui::test]
fn sidebar_favorites_activates_the_filter_chip_and_back_restores_all(cx: &mut TestAppContext) {
    let backend = Backend {
        favorites: vec!["gamma".into()],
        ..library_backend()
    };
    let (view, cx, _) = open(cx, backend, true);
    assert_eq!(visible(&view, cx), ["alpha", "beta", "gamma"]);
    focus(&view, cx, "nav.favorites");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(library_filter(&view, cx), LibraryFilter::Favorites);
    assert_eq!(visible(&view, cx), ["gamma"]);
    assert!(view.read_with(cx, |shell, _| shell.can_go_back()));
    // Re-selecting the active quick filter adds no history entry.
    let back_len = view.read_with(cx, |shell, _| shell.history().back_len());
    focus(&view, cx, "nav.favorites");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |shell, _| shell.history().back_len()),
        back_len
    );
    view.update_in(cx, Shell::go_back);
    cx.run_until_parked();
    assert_eq!(library_filter(&view, cx), LibraryFilter::All);
    assert_eq!(visible(&view, cx), ["alpha", "beta", "gamma"]);
    view.update_in(cx, Shell::go_forward);
    cx.run_until_parked();
    assert_eq!(library_filter(&view, cx), LibraryFilter::Favorites);
    assert_eq!(visible(&view, cx), ["gamma"]);
}

#[gpui::test]
fn sidebar_currently_playing_activates_the_running_filter(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx, library_backend(), true);
    harness
        .events
        .send(UiEvent::Session(SessionEvent::Started {
            session_id: SessionId::new("s1"),
            profile_name: Some("beta".into()),
            kind: SessionKind::Game,
            seq: 1,
        }))
        .expect("send");
    cx.run_until_parked();
    focus(&view, cx, "nav.currently-playing");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(library_filter(&view, cx), LibraryFilter::CurrentlyRunning);
    assert_eq!(visible(&view, cx), ["beta"]);
    assert_eq!(harness.backend.borrow().snapshots, 1, "no snapshot polling");
    view.update_in(cx, Shell::go_back);
    cx.run_until_parked();
    assert_eq!(library_filter(&view, cx), LibraryFilter::All);
    assert_eq!(visible(&view, cx), ["alpha", "beta", "gamma"]);
}

#[gpui::test]
fn sidebar_quick_filter_from_another_route_returns_there_on_back(cx: &mut TestAppContext) {
    let backend = Backend {
        favorites: vec!["gamma".into()],
        ..library_backend()
    };
    let (view, cx, _) = open(cx, backend, true);
    view.update_in(cx, |shell, window, cx| {
        shell.navigate(crate::shell::Route::Settings, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |shell, _| shell.route()),
        crate::shell::Route::Settings
    );
    focus(&view, cx, "nav.favorites");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |shell, _| shell.route()),
        crate::shell::Route::Library
    );
    assert_eq!(library_filter(&view, cx), LibraryFilter::Favorites);
    assert_eq!(visible(&view, cx), ["gamma"]);
    view.update_in(cx, Shell::go_back);
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |shell, _| shell.route()),
        crate::shell::Route::Settings
    );
}

#[gpui::test]
fn a_toolbar_filter_is_the_back_target_of_a_quick_filter(cx: &mut TestAppContext) {
    let backend = Backend {
        favorites: vec!["gamma".into()],
        ..library_backend()
    };
    let (view, cx, _) = open(cx, backend, true);
    // Toolbar path: no history entry of its own.
    send(
        &view,
        cx,
        LibraryIntent::SetFilter(LibraryFilter::Favorites),
    );
    assert_eq!(visible(&view, cx), ["gamma"]);
    focus(&view, cx, "nav.currently-playing");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(library_filter(&view, cx), LibraryFilter::CurrentlyRunning);
    view.update_in(cx, Shell::go_back);
    cx.run_until_parked();
    assert_eq!(
        library_filter(&view, cx),
        LibraryFilter::Favorites,
        "Back returns to the toolbar filter, not to All"
    );
    assert_eq!(visible(&view, cx), ["gamma"]);
}

#[gpui::test]
fn sidebar_favorites_is_inert_without_metadata(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, library_backend(), false);
    let focusable = view.update_in(cx, |shell, window, cx| {
        shell.focus_control(&FocusId::from("nav.favorites"), window, cx)
    });
    assert!(!focusable, "the sidebar Favorites filter is disabled");
    assert_eq!(library_filter(&view, cx), LibraryFilter::All);
}
