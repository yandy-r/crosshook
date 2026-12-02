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
