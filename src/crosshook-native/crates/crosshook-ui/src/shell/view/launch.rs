//! The launch flows and the console inside the shell (M2-07): creating them, following Hero
//! Detail's active profile and shown tab, the Launch button, and how the console is framed.
//!
//! The console drawer keeps its height in `[ui].console_drawer_height` (the shell's layout
//! preferences) and its collapsed state in the M1-43 pane entry `[ui.panes.console]`; a
//! collapsed drawer is drawn as the status bar with a Show toggle, so the page gets the room.

use std::rc::Rc;

use crosshook_widgets::a11y::Announcer;
use crosshook_widgets::overlay::{Overlays, ToastSpec};
use gpui::{AppContext as _, Context, Entity};

use super::{Shell, ShellHost};
use crate::platform::clipboard::{Clipboard, MemoryClipboard};
use crate::screens::console::{Console, ConsoleFrame, PersistCollapsed};
use crate::screens::hero::HeroScreen;
use crate::screens::launch::flow::{LaunchFlow, LaunchHost};
use crate::screens::launch::subtabs::LaunchSubTabs;
use crate::screens::nag_board::NagBoard;
use crate::shell::layout::{ConsoleMode, ShellLayout};
use crosshook_view_model::launch::warnings::LaunchWarning;

/// What the launch flows and the console need from outside.
#[derive(Clone)]
pub struct ShellLaunchHost {
    /// The launch and dependency-gate ports and the app-event subscription.
    pub flow: LaunchHost,
    /// The saved collapsed state of the console drawer.
    pub console_collapsed: bool,
    /// Saves the collapsed state with the drawer's current height (`[ui.panes.console]`).
    pub persist_console: Rc<dyn Fn(bool, u32)>,
    /// Where copied console lines go.
    pub clipboard: Rc<dyn Clipboard>,
}

/// Builds the console (always) and the launch flows (with a launch host), wired to Hero
/// Detail's active profile and, with the shell's nag board, drawing the launch area's banners
/// from it.
pub(super) fn create(
    host: &ShellHost,
    overlays: &Overlays,
    announcer: &Announcer,
    hero: &Option<Entity<HeroScreen>>,
    nags: Option<&Entity<NagBoard>>,
    cx: &mut Context<Shell>,
) -> (Entity<Console>, Option<Entity<LaunchFlow>>) {
    let (collapsed, persist, clipboard) = match &host.launch {
        Some(launch) => {
            let save = launch.persist_console.clone();
            let shell = cx.entity().downgrade();
            // Read the height after the toggle's update, so the shell is never re-entered.
            let persist: PersistCollapsed = Rc::new(move |collapsed, cx| {
                let (save, shell) = (save.clone(), shell.clone());
                cx.defer(move |cx| {
                    if let Some(shell) = shell.upgrade() {
                        save(collapsed, shell.read(cx).prefs().console_drawer_height);
                    }
                });
            });
            (launch.console_collapsed, persist, launch.clipboard.clone())
        }
        None => (
            false,
            Rc::new(|_, _: &mut gpui::App| {}) as PersistCollapsed,
            Rc::new(MemoryClipboard::default()) as Rc<dyn Clipboard>,
        ),
    };
    let console = cx.new(|_| Console::new(collapsed, persist, clipboard));
    cx.observe(&console, |_, _, cx| cx.notify()).detach();
    let flow = host.launch.as_ref().map(|launch| {
        let host = launch.flow.clone();
        let overlays = overlays.clone();
        let announcer: Rc<dyn crosshook_widgets::overlay::Announcer> = Rc::new(announcer.clone());
        let console = console.clone();
        let board = nags.cloned();
        cx.new(|cx| {
            let flow = LaunchFlow::new(host, console, overlays, cx).with_announcer(announcer);
            match board {
                Some(board) => flow.with_nags(board, cx),
                None => flow,
            }
        })
    });
    if let Some(flow) = &flow {
        cx.observe(flow, |_, _, cx| cx.notify()).detach();
        if let Some(hero) = hero {
            // Injection rows flow to the hero's Trainer tail in the same
            // frame the launch flow receives them.
            let trainer = hero.read(cx).trainer().clone();
            flow.update(cx, |flow, _| {
                flow.set_trainer_sink(Rc::new(move |id, update, cx| {
                    trainer.update(cx, |tab, cx| {
                        tab.on_session_update(id.as_str(), &update, cx);
                    });
                }));
            });
        }
        if let Some(options) = hero
            .as_ref()
            .and_then(|hero| hero.read(cx).launch_options().cloned())
        {
            let settle = options.clone();
            flow.update(cx, |flow, _| {
                flow.set_before_launch(Rc::new(move |then, cx| {
                    settle.update(cx, |options, cx| options.settle_then(then, cx));
                }));
            });
            forward_warnings(flow, options, cx);
        }
        if let Some(hero) = hero {
            let flow = flow.clone();
            cx.observe(hero, move |_, hero, cx| {
                let (profile, tab) = {
                    let vm = hero.read(cx).view_model();
                    (vm.active_profile().map(str::to_owned), vm.tab())
                };
                // The Launch options tab opening re-reads the platform facts
                // its banners show; this runs on the hero's notifications,
                // never in render.
                flow.update(cx, |flow, cx| flow.hero_tab_changed(tab, cx));
                match profile {
                    Some(profile) => {
                        flow.update(cx, |flow, cx| flow.set_profile(Some(&profile), cx));
                    }
                    None => flow.update(cx, LaunchFlow::hero_closed),
                }
            })
            .detach();
        }
    }
    (console, flow)
}

/// Forwards a started launch's advisories to the launch options' Offline
/// sub-tab, and their clearing (a sessions reset) as a reset, whenever they
/// change.
fn forward_warnings(
    flow: &Entity<LaunchFlow>,
    options: Entity<LaunchSubTabs>,
    cx: &mut Context<Shell>,
) {
    let mut last: Vec<LaunchWarning> = Vec::new();
    cx.observe(flow, move |_, flow, cx| {
        let shown = flow.read(cx).warnings().shown().to_vec();
        if shown == last {
            return;
        }
        options.update(cx, |options, cx| {
            if shown.is_empty() {
                options.on_sessions_reset(cx);
            } else {
                options.on_launch_warnings(&shown, cx);
            }
        });
        last = shown;
    })
    .detach();
}

impl Shell {
    /// The console (tests).
    pub fn console(&self) -> &Entity<Console> {
        &self.console
    }

    /// The launch flows (tests and Hero Detail).
    pub fn launch_flow(&self) -> Option<&Entity<LaunchFlow>> {
        self.launch.as_ref()
    }

    /// Hero Detail's Launch button: launch the game of `profile` through the flow, or explain
    /// that launching needs Classic when no launch host was given.
    pub(super) fn launch_from_hero(&mut self, profile: &str, cx: &mut Context<Self>) {
        let Some(flow) = self.launch.clone() else {
            let mut spec = ToastSpec::info("Launching is not in the native preview yet");
            spec.body = Some(format!(
                "Use Switch to Classic on the Launch options tab to launch {profile} now."
            ));
            self.overlays.toast(spec, cx);
            return;
        };
        let profile = profile.to_owned();
        flow.update(cx, |flow, cx| {
            flow.set_profile(Some(&profile), cx);
            flow.request_launch(crosshook_view_model::launch::LaunchAction::Game, cx);
        });
    }

    /// The console mode drawn: a collapsed drawer is the status bar.
    pub(super) fn console_mode(&self, layout: ShellLayout, cx: &gpui::App) -> ConsoleMode {
        if layout.console == ConsoleMode::Drawer && self.console.read(cx).model().is_collapsed() {
            ConsoleMode::StatusBar
        } else {
            layout.console
        }
    }

    /// How the console is framed for `layout` drawn as `mode`.
    pub(super) fn console_frame(layout: ShellLayout, mode: ConsoleMode) -> ConsoleFrame {
        match mode {
            ConsoleMode::Drawer => ConsoleFrame::Drawer,
            ConsoleMode::StatusBar => ConsoleFrame::StatusBar {
                expandable: layout.console == ConsoleMode::Drawer,
            },
        }
    }
}
