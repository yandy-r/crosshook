//! Bench probe for the production Library (`library_search`, `library_grid`, `library_list`,
//! `library_gamepad`).
//!
//! Unlike the stand-in [`super::open`] view, these scenarios run the real shell, so the numbers
//! cover the page users see: its filtering, cards, cover cache and layout. The probe only
//! observes the Library entity and emits markers; it never injects input.
//!
//! - Every scenario waits until the profiles are loaded and visible. `library_list` first
//!   switches the page to the list (stored in the isolated root, like a user's pick).
//! - `library_grid` and `library_list` then send `BENCH_BEGIN` on the first frame after READY:
//!   the runner's readiness signal before it waits for the page to go idle and scrolls.
//! - `library_search` focuses `library.search` on the first frame after READY and arms trial 0
//!   (clock samples, `BENCH_BEGIN`, `armed 0`). Each later query change marks `render n` and `armed n + 1` from
//!   the notification that applied it: the next frame drawn is the one that shows the filtered
//!   result, so it is the first commit after the mark (the runner's frame selection).
//! - `library_gamepad` selects the first visible card and focuses the grid (or list) on the
//!   first frame after READY, then arms trial 0 the same way. It needs the controller reader,
//!   which the shell starts only in controller mode (`[ui] controller_mode = "on"` in the
//!   isolated `settings.toml`); without an attached reader it prints `BENCH_ERROR:` and never
//!   arms. The runner's controller input reaches the shell as arrow keystrokes
//!   (`Shell::handle_gamepad`).
//!
//! How `library_gamepad` sees a focus change: the focused card is the grid's (or list's)
//! cursor, and a cursor move runs the list's `on_cursor` handler, which sends
//! `LibraryIntent::Select` for the card under it (`screens::library::states`). That reduce
//! notifies the Library entity, and the probe's `window.observe` callback compares the
//! view-model's `selected_index` with the last one: each change marks `render n` and
//! `armed n + 1` from that notification, before the frame that draws the moved focus ring, as
//! for `library_search`.

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::library::{LibraryIntent, LibraryViewMode, LoadState};
use crosshook_widgets::focus::FocusId;
use gpui::{App, Entity, WeakEntity, Window};

use crate::bridge::bench::{self, LibraryScenario};
use crate::screens::library::{LibraryScreen, SEARCH_ID};
use crate::shell::Shell;

/// What the Library showed in one notification.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Snapshot {
    loaded: bool,
    visible: usize,
    list: bool,
    query: String,
    /// The selected (focused) card's index among the visible cards.
    selected: Option<usize>,
}

/// What the probe does in answer to a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Action {
    ShowList,
    /// G4: the page is ready to scroll.
    Begin,
    /// G5: focus the search field, then arm trial 0.
    FocusAndArm,
    /// Select and focus the first card, then arm trial 0 ([`Probe::arm`]).
    FocusFirstCardAndArm,
    /// G5: trial `n` rendered, trial `n + 1` armed.
    Rendered(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Waiting,
    Ready,
    /// `library_gamepad` after [`Probe::arm`]: focus changes are trials.
    Armed,
}

/// The probe's decisions, free of gpui so they can be tested directly.
#[derive(Debug)]
struct Probe {
    scenario: LibraryScenario,
    phase: Phase,
    query: String,
    selected: Option<usize>,
    trial: u32,
}

impl Probe {
    fn new(scenario: LibraryScenario) -> Self {
        Self {
            scenario,
            phase: Phase::Waiting,
            query: String::new(),
            selected: None,
            trial: 0,
        }
    }

    /// `library_gamepad`: the first card is focused, so `selected` is trial 0's focus.
    fn arm(&mut self, selected: Option<usize>) {
        if self.scenario == LibraryScenario::Gamepad && self.phase == Phase::Ready {
            self.phase = Phase::Armed;
            self.selected = selected;
        }
    }

    fn rendered(&mut self) -> Action {
        let rendered = self.trial;
        self.trial += 1;
        Action::Rendered(rendered)
    }

    fn observe(&mut self, snapshot: Snapshot) -> Option<Action> {
        match self.phase {
            Phase::Waiting => {
                if !snapshot.loaded || snapshot.visible == 0 {
                    return None;
                }
                if self.scenario == LibraryScenario::List && !snapshot.list {
                    return Some(Action::ShowList);
                }
                self.phase = Phase::Ready;
                self.query = snapshot.query;
                Some(match self.scenario {
                    LibraryScenario::Search => Action::FocusAndArm,
                    LibraryScenario::Grid | LibraryScenario::List => Action::Begin,
                    LibraryScenario::Gamepad => Action::FocusFirstCardAndArm,
                })
            }
            Phase::Ready => {
                if self.scenario != LibraryScenario::Search || snapshot.query == self.query {
                    return None;
                }
                self.query = snapshot.query;
                Some(self.rendered())
            }
            Phase::Armed => {
                if snapshot.selected == self.selected {
                    return None;
                }
                self.selected = snapshot.selected;
                Some(self.rendered())
            }
        }
    }
}

pub(super) type FrameTask = Box<dyn FnOnce(&mut Window, &mut App)>;

/// Runs `task` on the first frame after READY was written: the runner ignores markers that come
/// before READY, and a warm 500-profile load can finish before the first frame is presented.
/// Until then it re-checks once per frame (a few frames at startup).
pub(super) fn after_ready(window: &mut Window, task: FrameTask) {
    window.on_next_frame(move |window, cx| {
        if bench::ready_written() {
            task(window, cx);
        } else {
            after_ready(window, task);
        }
    });
}

fn snapshot(library: &Entity<LibraryScreen>, cx: &App) -> Snapshot {
    let vm = library.read(cx).view_model();
    Snapshot {
        loaded: vm.load_state() == LoadState::Loaded,
        visible: vm.visible_len(),
        list: vm.view_mode() == LibraryViewMode::List,
        query: vm.query().to_owned(),
        selected: vm.selected_index(),
    }
}

/// `library_gamepad`'s arming: selects the first visible card, focuses the grid or list (its
/// cursor follows the selection), records that focus as trial 0's and arms it.
fn focus_first_card(
    shell: WeakEntity<Shell>,
    library: Entity<LibraryScreen>,
    probe: Rc<RefCell<Probe>>,
    scenario: LibraryScenario,
) -> FrameTask {
    Box::new(move |window, cx| {
        let Some(first) = library
            .read(cx)
            .view_model()
            .visible_at(0)
            .map(|card| card.name.clone())
        else {
            eprintln!("BENCH_ERROR: the Library has no card to focus");
            return;
        };
        library.update(cx, |screen, cx| {
            screen.send(LibraryIntent::Select(Some(first)), cx);
        });
        let items = library.read(cx).items_focus_id();
        let focused = shell
            .update(cx, |shell, cx| {
                shell
                    .gamepad_attached()
                    .then(|| shell.focus_control(&items, window, cx))
            })
            .ok()
            .flatten();
        match focused {
            None => eprintln!(
                "BENCH_ERROR: {} needs the controller reader ([ui] controller_mode = \"on\")",
                scenario.name()
            ),
            Some(false) => eprintln!("BENCH_ERROR: could not focus {items}"),
            Some(true) => {
                let selected = library.read(cx).view_model().selected_index();
                probe.borrow_mut().arm(selected);
                bench::arm_input(scenario.name());
            }
        }
    })
}

/// Observes the shell's Library for `scenario`. A shell without a Library page sends no marker,
/// so the runner stops with its begin timeout.
pub(crate) fn attach(
    shell: &Entity<Shell>,
    scenario: LibraryScenario,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(library) = shell.read(cx).library().cloned() else {
        eprintln!("BENCH_ERROR: the shell has no Library page");
        return;
    };
    let probe = Rc::new(RefCell::new(Probe::new(scenario)));
    let shell = shell.downgrade();
    let first = snapshot(&library, cx);
    let observe = {
        let probe = probe.clone();
        move |library: Entity<LibraryScreen>, window: &mut Window, cx: &mut App| {
            let action = probe.borrow_mut().observe(snapshot(&library, cx));
            match action {
                None => {}
                Some(Action::ShowList) => library.update(cx, |screen, cx| {
                    screen.send(LibraryIntent::SetViewMode(LibraryViewMode::List), cx);
                }),
                Some(Action::Begin) => after_ready(window, Box::new(|_, _| bench::begin())),
                Some(Action::FocusAndArm) => {
                    let shell = shell.clone();
                    after_ready(
                        window,
                        Box::new(move |window, cx| {
                            let focused = shell
                                .update(cx, |shell, cx| {
                                    shell.focus_control(&FocusId::from(SEARCH_ID), window, cx)
                                })
                                .unwrap_or(false);
                            if focused {
                                bench::arm_input(scenario.name());
                            } else {
                                eprintln!("BENCH_ERROR: could not focus {SEARCH_ID}");
                            }
                        }),
                    );
                }
                Some(Action::FocusFirstCardAndArm) => after_ready(
                    window,
                    focus_first_card(shell.clone(), library.clone(), probe.clone(), scenario),
                ),
                Some(Action::Rendered(trial)) => {
                    bench::scenario_mark(scenario.name(), trial, "render");
                    bench::scenario_mark(scenario.name(), trial + 1, "armed");
                }
            }
        }
    };
    window.observe(&library, cx, observe).detach();
    // The page may already be loaded (a fast store); replay the current state once.
    if first.loaded {
        library.update(cx, |_, cx| cx.notify());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded(visible: usize, list: bool, query: &str) -> Snapshot {
        Snapshot {
            loaded: true,
            visible,
            list,
            query: query.to_owned(),
            selected: None,
        }
    }

    fn focused(selected: Option<usize>) -> Snapshot {
        Snapshot {
            selected,
            ..loaded(500, false, "")
        }
    }

    fn loading() -> Snapshot {
        Snapshot {
            loaded: false,
            visible: 0,
            list: false,
            query: String::new(),
            selected: None,
        }
    }

    #[test]
    fn grid_begins_once_after_the_profiles_load() {
        let mut probe = Probe::new(LibraryScenario::Grid);
        assert_eq!(probe.observe(loading()), None);
        assert_eq!(probe.observe(loaded(0, false, "")), None);
        assert_eq!(probe.observe(loaded(500, false, "")), Some(Action::Begin));
        assert_eq!(probe.observe(loaded(500, false, "")), None);
        assert_eq!(probe.observe(loaded(0, false, "q")), None);
    }

    #[test]
    fn list_switches_the_view_before_it_begins() {
        let mut probe = Probe::new(LibraryScenario::List);
        assert_eq!(
            probe.observe(loaded(500, false, "")),
            Some(Action::ShowList)
        );
        assert_eq!(
            probe.observe(loaded(500, false, "")),
            Some(Action::ShowList)
        );
        assert_eq!(probe.observe(loaded(500, true, "")), Some(Action::Begin));
        assert_eq!(probe.observe(loaded(500, true, "")), None);
    }

    #[test]
    fn search_arms_then_marks_each_query_change_once() {
        let mut probe = Probe::new(LibraryScenario::Search);
        assert_eq!(probe.observe(loading()), None);
        assert_eq!(
            probe.observe(loaded(500, false, "")),
            Some(Action::FocusAndArm)
        );
        // Cover loads and other notifications without a query change mark nothing.
        assert_eq!(probe.observe(loaded(500, false, "")), None);
        assert_eq!(
            probe.observe(loaded(0, false, "q")),
            Some(Action::Rendered(0))
        );
        assert_eq!(probe.observe(loaded(0, false, "q")), None);
        assert_eq!(
            probe.observe(loaded(500, false, "")),
            Some(Action::Rendered(1))
        );
    }

    #[test]
    fn gamepad_focuses_the_first_card_then_marks_each_focus_change_once() {
        let mut probe = Probe::new(LibraryScenario::Gamepad);
        assert_eq!(probe.observe(loading()), None);
        assert_eq!(probe.observe(loaded(0, false, "")), None);
        assert_eq!(
            probe.observe(focused(None)),
            Some(Action::FocusFirstCardAndArm)
        );
        // Until it is armed, selecting the first card (or anything else) marks nothing.
        assert_eq!(probe.observe(focused(Some(0))), None);
        assert_eq!(probe.observe(focused(Some(3))), None);
        probe.arm(Some(0));
        // The notification of the arming selection itself, and cover loads, mark nothing.
        assert_eq!(probe.observe(focused(Some(0))), None);
        assert_eq!(probe.observe(focused(Some(1))), Some(Action::Rendered(0)));
        assert_eq!(probe.observe(focused(Some(1))), None);
        assert_eq!(probe.observe(focused(Some(0))), Some(Action::Rendered(1)));
        assert_eq!(probe.observe(focused(None)), Some(Action::Rendered(2)));
        // A second arm is ignored: the trial count keeps going.
        probe.arm(Some(5));
        assert_eq!(probe.observe(focused(Some(1))), Some(Action::Rendered(3)));
    }

    #[test]
    fn only_gamepad_arms_on_focus_and_ignores_queries() {
        for scenario in [
            LibraryScenario::Search,
            LibraryScenario::Grid,
            LibraryScenario::List,
        ] {
            let mut probe = Probe::new(scenario);
            probe.arm(Some(0));
            assert_ne!(probe.phase, Phase::Armed, "{scenario:?}");
        }
        let mut search = Probe::new(LibraryScenario::Search);
        assert_eq!(search.observe(focused(None)), Some(Action::FocusAndArm));
        assert_eq!(search.observe(focused(Some(2))), None);

        let mut gamepad = Probe::new(LibraryScenario::Gamepad);
        gamepad.observe(focused(None));
        gamepad.arm(Some(0));
        let query = Snapshot {
            query: "q".to_owned(),
            ..focused(Some(0))
        };
        assert_eq!(gamepad.observe(query), None);
    }
}
