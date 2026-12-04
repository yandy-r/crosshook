//! The Library's axe-like accessibility audits (YAN-797): the empty and populated page, and
//! the ultrawide context rail, over the recorded AccessKit tree.

use crosshook_view_model::library::LibraryViewMode;
use crosshook_widgets::a11y::snapshot;
use gpui::accesskit::Role;

use super::context::FakeSelection;
use super::*;
use crate::screens::a11y_names::{audit, named, recorded};

/// Classic: routes.a11y.test.tsx › LibraryPage accessibility (the empty Library): the empty
/// state's call to action and the toolbar are named controls.
#[gpui::test]
fn the_empty_library_passes_the_audit(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (_view, cx, _harness) = open(cx, Backend::default(), true);

    let nodes = recorded(cx);
    let (role, name) = named(&nodes, "library.empty.add-game");
    assert_eq!(role, Role::Button);
    assert!(!name.trim().is_empty(), "the empty state's CTA is named");

    let report = audit(cx, Some("library."));
    assert!(report.interactive > 0, "{report:?}");
    report.assert_clean();
}

/// Classic: routes.a11y.test.tsx › populated-fixture accessibility › LibraryPage with populated
/// profiles: the toolbar (search, chips, view toggles) and the cards, in the grid and the list,
/// are named controls.
#[gpui::test]
fn the_populated_library_passes_the_audit_in_grid_and_list(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (view, cx, _harness) = open(cx, library_backend(), true);

    for mode in [LibraryViewMode::Grid, LibraryViewMode::List] {
        send(&view, cx, LibraryIntent::SetViewMode(mode));
        let nodes = recorded(cx);
        // Kit's input owns the node: it is recorded as `<id>.kit`.
        let search = format!("{}.kit", super::super::toolbar::SEARCH_ID);
        let (role, name) = named(&nodes, &search);
        assert!(
            matches!(role, Role::TextInput | Role::SearchInput),
            "{mode:?}: {role:?}"
        );
        assert_eq!(name, "Search games", "{mode:?}");
        let cards = nodes
            .iter()
            .filter(|(_, role, _)| *role == Role::ListItem)
            .count();
        assert!(cards >= 2, "{mode:?}: the cards are drawn: {nodes:?}");

        let report = audit(cx, Some("library."));
        // Search, chips, sort, view toggles, Add game and the card's own buttons.
        assert!(report.interactive >= 8, "{mode:?}: {report:?}");
        report.assert_clean();
    }
}

/// Classic: components.a11y.test.tsx › ContextRail accessibility: at the ultrawide width the
/// rail's activity chart is one named image summarising the week, and its pinned-profile
/// buttons are named.
#[gpui::test]
fn the_context_rail_chart_is_a_named_image_and_the_rail_passes_the_audit(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let mut backend = library_backend();
    backend.favorites = vec!["alpha".into()];
    let (mut host, _harness) = shell_host(backend, true);
    host.library.as_mut().expect("library").selection = Some(Rc::new(FakeSelection(Rc::default())));
    let (view, cx) = open_host(cx, host);
    cx.simulate_resize(size(px(3440.), px(1440.)));
    cx.run_until_parked();
    send(&view, cx, LibraryIntent::Select(Some("alpha".into())));
    cx.run_until_parked();

    let nodes = recorded(cx);
    let (role, summary) = named(&nodes, "library.activity-chart");
    assert_eq!(role, Role::Image);
    assert!(
        summary.contains("launch"),
        "the chart's summary lists each day's launches: {summary:?}"
    );
    assert_eq!(
        summary.matches(',').count(),
        6,
        "seven days in the summary: {summary:?}"
    );
    let (role, name) = named(&nodes, "library.pin.alpha");
    assert_eq!(role, Role::Button);
    assert_eq!(name, "alpha");

    let report = audit(cx, Some("library."));
    assert!(report.interactive > 0, "{report:?}");
    report.assert_clean();
}
