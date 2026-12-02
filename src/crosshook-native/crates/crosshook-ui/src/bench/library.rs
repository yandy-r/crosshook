//! Bench probe for the production Library (`library_search`, `library_grid`, `library_list`).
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

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::library::{LibraryIntent, LibraryViewMode, LoadState};
use crosshook_widgets::focus::FocusId;
use gpui::{App, Entity, Window};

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
}

/// What the probe does in answer to a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Action {
    ShowList,
    /// G4: the page is ready to scroll.
    Begin,
    /// G5: focus the search field, then arm trial 0.
    FocusAndArm,
    /// G5: trial `n` rendered, trial `n + 1` armed.
    Rendered(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Waiting,
    Ready,
}

/// The probe's decisions, free of gpui so they can be tested directly.
#[derive(Debug)]
struct Probe {
    scenario: LibraryScenario,
    phase: Phase,
    query: String,
    trial: u32,
}

impl Probe {
    fn new(scenario: LibraryScenario) -> Self {
        Self {
            scenario,
            phase: Phase::Waiting,
            query: String::new(),
            trial: 0,
        }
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
                })
            }
            Phase::Ready => {
                if self.scenario != LibraryScenario::Search || snapshot.query == self.query {
                    return None;
                }
                self.query = snapshot.query;
                let rendered = self.trial;
                self.trial += 1;
                Some(Action::Rendered(rendered))
            }
        }
    }
}

type FrameTask = Box<dyn FnOnce(&mut Window, &mut App)>;

/// Runs `task` on the first frame after READY was written: the runner ignores markers that come
/// before READY, and a warm 500-profile load can finish before the first frame is presented.
/// Until then it re-checks once per frame (a few frames at startup).
fn after_ready(window: &mut Window, task: FrameTask) {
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
    }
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
        }
    }

    fn loading() -> Snapshot {
        Snapshot {
            loaded: false,
            visible: 0,
            list: false,
            query: String::new(),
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
}
