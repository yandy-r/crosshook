use std::cell::Cell;
use std::future::{pending, ready};
use std::rc::Rc;

use crosshook_view_model::compatibility::{Intent, Loaded, Rating, Report, Tab};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::theme::styles::Tone;
use gpui::{div, IntoElement as _, ParentElement as _, Render, TestAppContext};

use super::trainer::rating_tone;
use super::*;
use crate::bridge::LocalFuture;
use crate::testing;

/// What the fake port answers.
#[derive(Clone)]
pub(super) enum Answer {
    Reports(Vec<Report>),
    Failure(&'static str),
    Never,
}

pub(super) struct Fake {
    answer: Answer,
    calls: Rc<Cell<u32>>,
}

impl Fake {
    pub(super) fn host(answer: Answer) -> (CompatibilityHost, Rc<Cell<u32>>) {
        let calls = Rc::new(Cell::new(0));
        let host = CompatibilityHost {
            reports: Rc::new(Fake {
                answer,
                calls: calls.clone(),
            }),
            events: None,
            proton: None,
        };
        (host, calls)
    }
}

impl ReportsPort for Fake {
    fn reports(&self) -> LocalFuture<Result<Loaded, ServiceError>> {
        self.calls.set(self.calls.get() + 1);
        match self.answer.clone() {
            Answer::Reports(reports) => Box::pin(ready(Ok(Loaded::new(reports)))),
            Answer::Failure(message) => {
                Box::pin(ready(Err(ServiceError::new(ServiceErrorKind::Io, message))))
            }
            Answer::Never => Box::pin(pending()),
        }
    }
}

fn report(game: &str, trainer: &str, tags: &[&str]) -> Report {
    Report {
        id: format!("tap::{game}.json"),
        tap_url: "https://example.invalid/tap.git".into(),
        relative_path: format!("{game}.json"),
        game: game.into(),
        trainer: trainer.into(),
        platform_tags: tags.iter().map(|tag| (*tag).into()).collect(),
        ..Report::default()
    }
}

fn three() -> Vec<Report> {
    vec![
        report("Elden Ring", "Cheat Engine", &["linux"]),
        report("Hades", "FLiNG", &["linux", "steam-deck"]),
        report("Hollow Knight", "Cheat Engine", &[]),
    ]
}

pub(super) struct Harness {
    pub(super) screen: Entity<CompatibilityScreen>,
    focus: FocusLayer,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        self.focus.begin_frame(window, cx);
        let body = build(&self.screen, &mut self.focus, window, cx);
        self.focus
            .install(div().child(body), |this| &mut this.focus, cx)
            .into_any_element()
    }
}

pub(super) fn open(
    cx: &mut TestAppContext,
    host: CompatibilityHost,
) -> (testing::Simulator, Entity<Harness>) {
    testing::open_at(cx, (1100., 1700.), |window, cx| {
        let screen = cx.new(|cx| CompatibilityScreen::new(host, window, cx));
        cx.new(|cx| {
            cx.observe(&screen, |_, _, cx| cx.notify()).detach();
            Harness {
                screen,
                focus: FocusLayer::new("compatibility", cx),
            }
        })
    })
    .unwrap()
}

fn shown(harness: &Entity<Harness>, cx: &mut TestAppContext) -> usize {
    harness.read_with(cx, |harness, cx| {
        harness.screen.read(cx).model.shown().len()
    })
}

#[gpui::test]
fn the_page_draws_its_classic_headings_tabs_and_pills(cx: &mut TestAppContext) {
    let (host, calls) = Fake::host(Answer::Reports(three()));
    let (sim, _) = open(cx, host);
    assert_eq!(calls.get(), 1, "the mount reads the reports once");
    for text in [
        "Compatibility hub",
        "Keep trainer reports and Proton runtimes in the same workflow",
        "Workspace",
        "Trainer reports and Proton releases",
        "Trainer database",
        "Trainer compatibility database",
        "pill:Active: Trainer",
        "pill:3 trainer reports indexed",
        "pill:Profiles: ~/.config/crosshook/profiles",
        "pill:Compat tools: ~/.local/share/Steam/compatibilitytools.d",
        "pill:3 of 3 entries",
        "tab:compatibility.tab.0",
        "tab:compatibility.tab.1",
    ] {
        assert!(sim.drawn(cx, text).is_some(), "{text} is drawn");
    }
    assert_eq!(sim.find(cx, "compatibility.tab.0").label(), Some("Trainer"));
    assert_eq!(sim.find(cx, "compatibility.tab.1").label(), Some("Proton"));
    for id in [
        "compatibility.filter.game",
        "compatibility.filter.trainer",
        "compatibility.filter.platform",
    ] {
        assert!(sim.try_find(cx, id).is_some(), "{id} is drawn");
    }
}

#[gpui::test]
fn filters_and_results_start_open_and_fold_on_demand(cx: &mut TestAppContext) {
    let (host, _) = Fake::host(Answer::Reports(three()));
    let (sim, _) = open(cx, host);
    for section in ["filters", "results"] {
        assert!(sim
            .try_find(cx, format!("compatibility.section.{section}"))
            .is_some());
    }
    assert!(sim
        .drawn(cx, "collapsible-open:compatibility.section.filters")
        .is_some());
    assert!(sim
        .drawn(cx, "collapsible-open:compatibility.section.results")
        .is_some());

    sim.click(cx, "compatibility.section.filters");
    assert!(sim.try_find(cx, "compatibility.filter.game").is_none());
    assert!(sim.drawn(cx, "compatibility.card.0").is_some());
    sim.click(cx, "compatibility.section.results");
    assert!(sim.drawn(cx, "compatibility.card.0").is_none());
    sim.click(cx, "compatibility.section.filters");
    assert!(sim.try_find(cx, "compatibility.filter.game").is_some());
}

#[gpui::test]
fn a_card_shows_the_report_with_untrusted_text_flattened(cx: &mut TestAppContext) {
    let mut full = report("Hades", "FLiNG", &["linux", "steam-deck"]);
    full.trainer_version = Some("2.0".into());
    full.rating = Rating::Platinum;
    full.game_version = Some("1.38".into());
    full.proton_version = Some("GE-Proton9-1".into());
    full.author = Some("Someone".into());
    full.description = Some("Runs well".into());
    let mut hostile = report("Evil\u{202e}\nGame", "Trainer", &[]);
    hostile.id = "tap::evil.json".into();
    let (host, _) = Fake::host(Answer::Reports(vec![full, hostile]));
    let (sim, _) = open(cx, host);
    for text in [
        "Hades",
        "FLiNG • 2.0",
        "pill:Platinum",
        "pill:linux",
        "pill:steam-deck",
        "pill:Game 1.38",
        "pill:Proton GE-Proton9-1",
        "pill:By Someone",
        "Runs well",
        "https://example.invalid/tap.git +1",
        "Evil Game",
    ] {
        assert!(sim.drawn(cx, text).is_some(), "{text} is drawn");
    }
    assert!(sim.drawn(cx, "compatibility.card.1").is_some());
}

#[gpui::test]
fn typing_narrows_the_cards_once_the_background_pass_answers(cx: &mut TestAppContext) {
    let (host, _) = Fake::host(Answer::Reports(three()));
    let (sim, harness) = open(cx, host);
    assert_eq!(shown(&harness, cx), 3);
    assert!(sim.drawn(cx, "compatibility.card.2").is_some());

    sim.click(cx, "compatibility.filter.game");
    sim.type_text(cx, "hol");
    cx.run_until_parked();
    sim.render(cx);
    assert_eq!(shown(&harness, cx), 1);
    assert!(sim.drawn(cx, "compatibility.card.0").is_some());
    assert!(sim.drawn(cx, "compatibility.card.1").is_none());
    assert!(sim.drawn(cx, "pill:1 of 3 entries").is_some());
    assert!(sim.drawn(cx, "Hollow Knight").is_some());

    sim.click(cx, "compatibility.filter.trainer");
    sim.type_text(cx, "fling");
    cx.run_until_parked();
    sim.render(cx);
    assert_eq!(shown(&harness, cx), 0);
    assert!(sim
        .drawn(
            cx,
            "status:No indexed community compatibility entries are available yet."
        )
        .is_some());
}

#[gpui::test]
fn a_long_report_list_filters_without_stalling_an_update(cx: &mut TestAppContext) {
    let reports: Vec<Report> = (0..3000)
        .map(|index| {
            report(
                &format!("Game {index}"),
                &format!("Trainer {}", index % 40),
                &["linux"],
            )
        })
        .collect();
    let (host, _) = Fake::host(Answer::Reports(reports));
    let (sim, harness) = open(cx, host);
    assert_eq!(shown(&harness, cx), 3000);
    sim.click(cx, "compatibility.filter.game");
    sim.type_text(cx, "game 29");
    cx.run_until_parked();
    sim.render(cx);
    // "Game 29", "Game 290".."Game 299" and "Game 2900".."Game 2999".
    assert_eq!(shown(&harness, cx), 111);
    assert!(sim.drawn(cx, "compatibility.card.0").is_some());
}

#[gpui::test]
fn each_tab_keeps_its_state_while_the_other_shows(cx: &mut TestAppContext) {
    let (host, calls) = Fake::host(Answer::Reports(three()));
    let (sim, harness) = open(cx, host);
    sim.click(cx, "compatibility.filter.game");
    sim.type_text(cx, "hol");
    cx.run_until_parked();
    sim.render(cx);

    sim.click(cx, "compatibility.tab.1");
    assert!(sim.drawn(cx, "pill:Active: Proton").is_some());
    assert!(sim.try_find(cx, "compatibility.filter.game").is_none());
    assert!(sim.try_find(cx, "compatibility.proton.unlinked").is_some());

    sim.click(cx, "compatibility.tab.0");
    harness.read_with(cx, |harness, cx| {
        let view = harness.screen.read(cx);
        assert_eq!(view.model.tab(), Tab::Trainer);
        assert_eq!(view.model.query().game, "hol");
    });
    assert_eq!(shown(&harness, cx), 1);
    assert!(sim.drawn(cx, "compatibility.card.0").is_some());
    assert!(sim.drawn(cx, "compatibility.card.1").is_none());
    assert_eq!(calls.get(), 1, "switching tabs does not read again");
}

#[gpui::test]
fn loading_wins_over_everything_until_the_reports_arrive(cx: &mut TestAppContext) {
    let (host, _) = Fake::host(Answer::Never);
    let (sim, _) = open(cx, host);
    assert!(sim
        .drawn(cx, "status:Loading compatibility data...")
        .is_some());
    assert!(sim.drawn(cx, "pill:Syncing trainer reports").is_some());
}

#[gpui::test]
fn a_failed_read_shows_the_error_inline_and_a_retry_recovers(cx: &mut TestAppContext) {
    let (host, calls) = Fake::host(Answer::Failure("community index unreadable"));
    let (sim, harness) = open(cx, host);
    assert!(sim.drawn(cx, "alert:community index unreadable").is_some());
    assert!(sim
        .drawn(cx, "pill:Trainer data has inline errors")
        .is_some());
    assert!(sim.drawn(cx, "compatibility.card.0").is_none());

    harness.update(cx, |harness, cx| {
        harness.screen.update(cx, CompatibilityScreen::load);
    });
    sim.render(cx);
    assert_eq!(calls.get(), 2, "entering the route reads again");
}

#[gpui::test]
fn nothing_indexed_shows_the_empty_message(cx: &mut TestAppContext) {
    let (host, _) = Fake::host(Answer::Reports(Vec::new()));
    let (sim, _) = open(cx, host);
    assert!(sim
        .drawn(
            cx,
            "status:No indexed community compatibility entries are available yet."
        )
        .is_some());
    assert!(sim
        .drawn(cx, "pill:No trainer reports indexed yet")
        .is_some());
    assert!(sim.drawn(cx, "pill:0 of 0 entries").is_some());
}

#[test]
fn rating_badges_use_classics_tones() {
    assert_eq!(rating_tone(Rating::Unknown), Tone::Neutral);
    assert_eq!(rating_tone(Rating::Broken), Tone::Danger);
    assert_eq!(rating_tone(Rating::Partial), Tone::Warning);
    assert_eq!(rating_tone(Rating::Working), Tone::Success);
    assert_eq!(rating_tone(Rating::Platinum), Tone::Info);
}

#[test]
fn the_route_default_focus_is_the_first_tab() {
    assert_eq!(
        crate::shell::Route::Compatibility
            .info()
            .gamepad
            .default_focus,
        DEFAULT_FOCUS
    );
    assert!(DEFAULT_FOCUS.starts_with(FOCUS_PREFIX));
}

#[gpui::test]
fn the_same_report_twice_draws_two_cards(cx: &mut TestAppContext) {
    // One repository subscribed on two branches lists the same manifest twice.
    let twin = report("Hades", "FLiNG", &["linux"]);
    let (host, _) = Fake::host(Answer::Reports(vec![twin.clone(), twin]));
    let (sim, harness) = open(cx, host);
    assert_eq!(shown(&harness, cx), 2);
    assert!(sim.drawn(cx, "compatibility.card.0").is_some());
    assert!(sim.drawn(cx, "compatibility.card.1").is_some());
}

/// The id of the focused control, and whether the last frame drew a control with that id.
fn focused_control(harness: &Entity<Harness>, cx: &mut TestAppContext) -> Option<String> {
    harness.read_with(cx, |harness, _| {
        harness
            .focus
            .zones()
            .focused()
            .map(|id| id.as_str().to_owned())
    })
}

#[gpui::test]
fn focus_stays_on_the_page_when_the_focused_cards_go_away(cx: &mut TestAppContext) {
    let (host, _) = Fake::host(Answer::Reports(three()));
    let (sim, harness) = open(cx, host);
    let focus_cards =
        |harness: &Entity<Harness>, cx: &mut TestAppContext, sim: &testing::Simulator| {
            cx.update_window(sim.window(), |_, window, cx| {
                harness.update(cx, |harness, cx| {
                    assert!(harness
                        .focus
                        .focus(&FocusId::from("compatibility.cards"), window, cx));
                });
            })
            .unwrap();
            sim.render(cx);
            assert_eq!(
                focused_control(harness, cx).as_deref(),
                Some("compatibility.cards")
            );
        };
    let sane = |harness: &Entity<Harness>, cx: &mut TestAppContext, why: &str| {
        let focused = focused_control(harness, cx);
        assert!(
            focused
                .as_deref()
                .is_some_and(|id| id.starts_with("compatibility.")),
            "{why}: focus is on a page control, not {focused:?}"
        );
        assert_ne!(focused.as_deref(), Some("compatibility.cards"), "{why}");
    };

    // Every card is filtered away.
    focus_cards(&harness, cx, &sim);
    harness.update(cx, |harness, cx| {
        harness.screen.update(cx, |screen, cx| {
            screen.send(Intent::SetGame("zzz".into()), cx);
        });
    });
    sim.render(cx);
    assert_eq!(shown(&harness, cx), 0);
    sane(&harness, cx, "filtered to empty");

    // The reports are read again (Loading replaces the list).
    harness.update(cx, |harness, cx| {
        harness.screen.update(cx, |screen, cx| {
            screen.send(Intent::SetGame(String::new()), cx);
        });
    });
    sim.render(cx);
    assert_eq!(shown(&harness, cx), 3);
    focus_cards(&harness, cx, &sim);
    harness.update(cx, |harness, cx| {
        harness.screen.update(cx, |screen, cx| {
            screen.send(Intent::Resync, cx);
        });
    });
    sim.render(cx);
    sane(&harness, cx, "resync");
}
