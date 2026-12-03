use std::future::ready;

use crosshook_view_model::community::browse::{Page, Request, Row};
use crosshook_view_model::community::taps::{Snapshot, Tap};
use crosshook_view_model::ServiceError;
use crosshook_widgets::focus::{FocusId, FocusLayer};
use gpui::{div, IntoElement as _, ParentElement as _, Render, TestAppContext};

use super::*;
use crate::bridge::{community::StartedSync, LocalFuture};
use crate::testing;

struct Fixture;

impl TapPort for Fixture {
    fn load(&self) -> LocalFuture<Result<Snapshot, ServiceError>> {
        Box::pin(ready(Ok(Snapshot {
            taps: vec![],
            offline: true,
            catalog_available: true,
        })))
    }

    fn add(&self, _: Tap) -> LocalFuture<Result<Vec<Tap>, ServiceError>> {
        unreachable!("the fixture does not edit taps")
    }

    fn remove(&self, _: Tap) -> LocalFuture<Result<Vec<Tap>, ServiceError>> {
        unreachable!("the fixture does not edit taps")
    }

    fn sync(&self) -> LocalFuture<Result<StartedSync, ServiceError>> {
        unreachable!("the fixture is offline")
    }
}

impl CatalogPort for Fixture {
    fn page(&self, request: &Request) -> LocalFuture<Result<Page, ServiceError>> {
        let offset = request.offset as usize;
        let total = if request.filters.text.is_empty() {
            1000
        } else {
            1
        };
        Box::pin(async move {
            let rows = (offset..(offset + 200).min(total))
                .map(|index| Row {
                    key: ("tap".into(), "/tap".into(), format!("game-{index}.json")),
                    title: format!("Game {index}"),
                    trainer: None,
                    compatibility: Some("working".into()),
                    loading_mode: Some("source_directory".into()),
                    manifest: Some(PathBuf::from(format!("/tap/game-{index}.json"))),
                })
                .collect();
            Ok(Page {
                rows,
                total,
                offline: true,
                ..Page::default()
            })
        })
    }
}

struct Harness {
    screen: Entity<BrowseScreen>,
    focus: FocusLayer,
    chosen: Option<PathBuf>,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        self.focus.begin_frame(window, cx);
        let body = build_community(&self.screen, &mut self.focus, window, cx);
        self.focus
            .install(div().child(body), |this| &mut this.focus, cx)
            .into_any_element()
    }
}

#[gpui::test]
fn browse_pages_one_thousand_rows_and_activates_the_keyboard_cursor(cx: &mut TestAppContext) {
    let (sim, harness) = testing::open_at(cx, (1000., 900.), |window, cx| {
        let api = Rc::new(Fixture);
        let screen = cx.new(|cx| BrowseScreen::with_ports(api.clone(), api, window, cx));
        cx.new(|cx| {
            cx.observe(&screen, |_, _, cx| cx.notify()).detach();
            cx.subscribe(&screen, |harness: &mut Harness, _, chosen, _| {
                harness.chosen = Some(chosen.0.clone());
            })
            .detach();
            Harness {
                screen,
                focus: FocusLayer::new("community", cx),
                chosen: None,
            }
        })
    })
    .unwrap();
    sim.render(cx);
    assert!(sim.drawn(cx, "community.row.0").is_some());
    assert!(sim.drawn(cx, "community.row.199").is_none());
    for _ in 0..4 {
        sim.click(cx, "community.more");
    }
    harness.update(cx, |harness, cx| {
        let view = harness.screen.read(cx);
        assert_eq!(view.model.total, 1000);
        assert_eq!(view.rows.count(), 1000);
        assert!(view.model.offline);
    });
    assert!(sim.drawn(cx, "community.row.999").is_none());
    cx.update_window(sim.window(), |_, window, cx| {
        harness.update(cx, |harness, cx| {
            assert!(harness
                .focus
                .focus(&FocusId::from("community.results"), window, cx));
        });
    })
    .unwrap();
    sim.tap_key(cx, "end");
    assert!(sim.drawn(cx, "community.row.999").is_some());
    sim.tap_key(cx, "enter");
    harness.update(cx, |harness, _| {
        assert_eq!(harness.chosen, Some(PathBuf::from("/tap/game-999.json")));
    });

    sim.click(cx, "community.search");
    sim.type_text(cx, "Game");
    sim.render(cx);
    harness.update(cx, |harness, cx| {
        assert_eq!(harness.screen.read(cx).rows.count(), 1);
    });
}
