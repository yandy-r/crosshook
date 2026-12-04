//! The shell's onboarding entry points (YAN-870, M3-07): the first-run wizard, Library "Add
//! game", Settings > General "Run setup wizard" and the command palette's "Run setup wizard"
//! (YAN-2815). They all open the one [`OnboardingWizardView`] the shell owns, in create mode.
//!
//! # First run
//!
//! When the shell is built it asks the host once ([`OnboardingHost::first_run`], the startup
//! report's `show && !has_profiles`) and opens the wizard if setup is due. The answer arrives on
//! gpui's executor: nothing sleeps or polls, and the first frame is already drawn when the
//! modal opens. The read happens exactly once per app run ([`FirstRun`]); the startup-report
//! refresh events are deliberately not consumed, so a later `StartupJobFinished` or `Resync`
//! can never re-open a wizard the user skipped. (`onboarding_completed` is set by Skip and by a
//! saved profile, so a restart does not show it again either.)
//!
//! The first run is over as soon as the wizard has opened from anywhere: an entry point that
//! opens it before the answer arrives marks it done, and the late answer is ignored (no second
//! modal, no warning, the draft is not reset).
//!
//! # With the crash notice
//!
//! The crash notice never waits for the first-run read. `app.rs` hands it to
//! [`Shell::show_startup_notice`], which opens it at once and counts it as open until it closes
//! (any way: Dismiss, Escape, the overlay stack). When the answer says setup is due while a
//! startup notice is open, the wizard waits for the last one to close and then opens, so the
//! notice is always the top (first) modal and nothing waits on the read. Any number of notices
//! may be open; the wizard opens after the last.
//!
//! # Add game, Settings and the palette
//!
//! Add game and Settings call [`Shell::open_wizard`] through a callback the shell puts in the
//! Library and Settings hosts; the palette command calls it directly. When the wizard closes
//! with a saved profile, the Library selects it (Classic `handleAddGameComplete`), and a wizard
//! started from another route lands on the Library so the new profile is visible. Skipping
//! changes nothing. When it cannot open (it is already open, or the overlay stack is full) a
//! toast says so ([`SETUP_ALREADY_RUNNING`]). Over any other dialog the palette command does
//! not call it; it asks to close that dialog first, like navigation.

use std::rc::Rc;

use crosshook_widgets::overlay::{Overlays, ToastSpec};
use gpui::{App, AppContext as _, Context, Entity, WeakEntity, Window};

use super::Shell;
use crate::bridge::stall;
use crate::screens::onboarding::{OnboardingHost, OnboardingWizardView, OpenHostTools};
use crate::shell::Route;

/// The toast when Add game, Settings or the palette's Run setup wizard cannot open the wizard.
pub const SETUP_ALREADY_RUNNING: &str = "Setup is already running.";

/// Tells the shell that a startup notice it opened has closed, however it closed.
pub type NoticeClosed = Rc<dyn Fn(&mut Window, &mut App)>;

/// Opens the crash notice (or any other startup dialog that must stay on top of the first-run
/// wizard) on the overlays. It must call the [`NoticeClosed`] callback when the dialog closes
/// and returns whether it opened (the stack can be full; the callback is then never called).
pub type StartupNotice = Box<dyn FnOnce(&Overlays, NoticeClosed, &mut App) -> bool>;

/// Where the once-per-run first-run read is.
enum FirstRun {
    /// The host has a read and it has not been started yet.
    Unread,
    /// Asked; the answer has not arrived and no entry point has opened the wizard.
    Reading,
    /// Answered, the wizard opened from somewhere, or the host has no read; never asked (or
    /// acted on) again this run.
    Done,
}

/// The onboarding host, the wizard it builds, and the first-run state.
pub(super) struct Onboarding {
    host: OnboardingHost,
    /// Built on the first open. `OnboardingWizardView::new` builds a `ProfileEditorView`, and
    /// its constructor sends `Mount`, whose `LoadContext` effect reads the Steam client path,
    /// the trainer catalog and the profile names: a service call that must not run at shell
    /// start for a modal most runs never open.
    wizard: Option<Entity<OnboardingWizardView>>,
    first_run: FirstRun,
    /// How many startup notices are open.
    notices_open: usize,
    /// Setup is due and waits for the open startup notices to close.
    wizard_waiting: bool,
}

/// A callback that opens the wizard from a page (Library Add game, Settings), for the shell to
/// put in that page's host.
pub(super) fn open_wizard_fn(shell: WeakEntity<Shell>) -> Rc<dyn Fn(&mut Window, &mut App)> {
    Rc::new(move |window, cx| {
        shell
            .update(cx, |shell, cx| {
                shell.open_wizard(window, cx);
            })
            .ok();
    })
}

/// The wizard's way to the Host Tools page: the shell navigates there once the wizard closed.
fn open_host_tools_fn(shell: WeakEntity<Shell>) -> OpenHostTools {
    Rc::new(move |window, cx| {
        shell
            .update(cx, |shell, cx| shell.navigate(Route::HostTools, window, cx))
            .ok();
    })
}

impl Onboarding {
    /// The onboarding state when the host has an onboarding host. Builds nothing: the wizard is
    /// built on its first open.
    pub(super) fn create(host: &super::ShellHost) -> Option<Self> {
        let host = host.onboarding.clone()?;
        let first_run = if host.first_run.is_some() {
            FirstRun::Unread
        } else {
            FirstRun::Done
        };
        Some(Self {
            host,
            wizard: None,
            first_run,
            notices_open: 0,
            wizard_waiting: false,
        })
    }
}

impl Shell {
    /// The onboarding wizard once it has been built (tests): `None` until the first open.
    pub fn onboarding(&self) -> Option<&Entity<OnboardingWizardView>> {
        self.onboarding
            .as_ref()
            .and_then(|onboarding| onboarding.wizard.as_ref())
    }

    /// Asks the host once whether setup is due. Called when the shell is built; later calls do
    /// nothing.
    pub(super) fn start_first_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(onboarding) = &mut self.onboarding else {
            return;
        };
        let Some(read) = onboarding.host.first_run.clone() else {
            return;
        };
        if !matches!(onboarding.first_run, FirstRun::Unread) {
            return;
        }
        onboarding.first_run = FirstRun::Reading;
        let due = read();
        cx.spawn_in(window, async move |shell, cx| {
            let due = due.await;
            shell
                .update_in(cx, |shell, window, cx| {
                    stall::time_update(std::any::type_name::<Shell>(), || {
                        shell.first_run_answered(due, window, cx);
                    });
                })
                .ok();
        })
        .detach();
    }

    /// The first-run answer arrived. Ignored when an entry point already opened the wizard
    /// (the first run is `Done`); otherwise a due setup opens the wizard, after the startup
    /// notices when some are open.
    fn first_run_answered(&mut self, due: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(onboarding) = &mut self.onboarding else {
            return;
        };
        if !matches!(onboarding.first_run, FirstRun::Reading) {
            return;
        }
        onboarding.first_run = FirstRun::Done;
        if !due {
            return;
        }
        if onboarding.notices_open > 0 {
            onboarding.wizard_waiting = true;
            return;
        }
        self.open_first_run_wizard(window, cx);
    }

    /// Opens a startup dialog (the crash notice) at once and counts it until it closes, so the
    /// first-run wizard opens after it, not under it.
    pub fn show_startup_notice(&mut self, notice: StartupNotice, cx: &mut Context<Self>) {
        let shell = cx.weak_entity();
        let closed: NoticeClosed = Rc::new(move |window, cx| {
            shell
                .update(cx, |shell, cx| shell.startup_notice_closed(window, cx))
                .ok();
        });
        let overlays = self.overlays.clone();
        if notice(&overlays, closed, cx) {
            if let Some(onboarding) = &mut self.onboarding {
                onboarding.notices_open += 1;
            }
        }
    }

    /// A startup notice closed: when it was the last and setup is waiting, the wizard opens.
    fn startup_notice_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(onboarding) = &mut self.onboarding else {
            return;
        };
        onboarding.notices_open = onboarding.notices_open.saturating_sub(1);
        if onboarding.notices_open == 0 && std::mem::take(&mut onboarding.wizard_waiting) {
            self.open_first_run_wizard(window, cx);
        }
    }

    /// Opens the wizard for the first run. Not an error when it is open already.
    fn open_first_run_wizard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.wizard_open(cx) {
            return;
        }
        if !self.try_open_wizard(window, cx) {
            tracing::warn!("the first-run setup wizard could not open");
        }
    }

    /// Whether the onboarding wizard is open (the palette's Run setup wizard reports it).
    pub(super) fn wizard_open(&self, cx: &App) -> bool {
        self.onboarding()
            .is_some_and(|wizard| wizard.read(cx).is_open())
    }

    /// Opens the wizard from an entry point (Add game, Run setup wizard). When it cannot open (it
    /// is open, or the overlay stack is full) a toast says so.
    pub fn open_wizard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.onboarding.is_none() || self.try_open_wizard(window, cx) {
            return;
        }
        tracing::warn!("the setup wizard could not open");
        self.overlays
            .toast(ToastSpec::info(SETUP_ALREADY_RUNNING), cx);
    }

    /// Opens the wizard in create mode, building it on first use. Returns whether it opened:
    /// not when the shell has no onboarding host, the wizard is already open, or the overlay
    /// stack is full. Opening it ends the first run (a late first-run answer is ignored) and
    /// cancels a wizard waiting for a startup notice.
    fn try_open_wizard(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let nags = self.nags.clone();
        // The Runtime and Review stages link to Host Tools when its page is hosted (YAN-2817).
        let host_tools = (self.host.host_tools.is_some() && nags.is_some())
            .then(|| open_host_tools_fn(cx.weak_entity()));
        let Some(onboarding) = &mut self.onboarding else {
            return false;
        };
        let wizard = match &onboarding.wizard {
            Some(wizard) => wizard.clone(),
            None => {
                let host = onboarding.host.clone();
                // The Review stage's reminders follow the shell's nag board (YAN-2814).
                let wizard = cx.new(|cx| {
                    let wizard = OnboardingWizardView::new(host, window, cx);
                    let wizard = match nags {
                        Some(board) => wizard.with_nags(board, cx),
                        None => wizard,
                    };
                    match host_tools {
                        Some(open) => wizard.with_host_tools(open),
                        None => wizard,
                    }
                });
                onboarding.wizard = Some(wizard.clone());
                wizard
            }
        };
        let overlays = self.overlays.clone();
        let shell = cx.weak_entity();
        let opened = wizard.update(cx, |wizard, cx| {
            wizard.open(
                &overlays,
                None,
                move |created, window, cx| {
                    shell
                        .update(cx, |shell, cx| shell.wizard_closed(created, window, cx))
                        .ok();
                },
                window,
                cx,
            )
        });
        if opened {
            if let Some(onboarding) = &mut self.onboarding {
                onboarding.first_run = FirstRun::Done;
                onboarding.wizard_waiting = false;
            }
        }
        opened
    }

    /// The wizard closed: a saved profile becomes the Library's selection, on the Library.
    fn wizard_closed(
        &mut self,
        created: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = created else {
            return;
        };
        if self.route() != Route::Library {
            self.navigate_to(self.library_destination(cx), window, cx);
        }
        if let Some(library) = &self.library {
            library.update(cx, |screen, cx| screen.select_created(name, window, cx));
        }
    }
}
