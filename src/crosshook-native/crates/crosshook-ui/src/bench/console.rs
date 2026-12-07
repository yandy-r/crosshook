//! G8 `console_throughput` (YAN-2718): the production console in the bench view's console slot,
//! fed the go-started replay through a launch session's [`SessionFeed`].
//!
//! The view attaches one game session and hands each feed update to [`Console::update`], as the
//! launch flow does. On the session's exit it reports what the ring kept
//! ([`bench::console_ring`]) and tags the next paint, which draws the replay's last lines.

use std::rc::Rc;

use crosshook_view_model::library::{SessionId, SessionKind};
use crosshook_widgets::focus::FocusLayer;
use gpui::{AnyElement, App, AppContext as _, Context, Entity, SharedString, Window};

use super::BenchView;
use crate::bridge::bench::{self, console_feed, Update};
use crate::bridge::{EventSource as _, SessionFeed, SessionUpdate};
use crate::platform::clipboard::MemoryClipboard;
use crate::screens::console::{self, Console, ConsoleFrame};

/// The production console the bench view shows instead of its stand-in log.
pub(super) struct ProductionConsole {
    console: Entity<Console>,
}

impl ProductionConsole {
    /// An expanded console that persists nothing and copies to memory only.
    pub(super) fn new(cx: &mut Context<BenchView>) -> Self {
        let console = cx.new(|_| {
            Console::new(
                false,
                Rc::new(|_, _| {}),
                Rc::new(MemoryClipboard::default()),
            )
        });
        // The shell redraws when the console notifies; so does the bench view.
        cx.observe(&console, |_, _, cx| cx.notify()).detach();
        Self { console }
    }

    /// The console drawer, as the shell builds it.
    pub(super) fn build(
        &self,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        console::build(
            &self.console,
            ConsoleFrame::Drawer,
            &SharedString::default(),
            None,
            focus,
            window,
            cx,
        )
    }

    /// Attaches the bench session and feeds it every update of `feed` until its exit.
    pub(super) fn follow(
        &self,
        feed: SessionFeed,
        window: &mut Window,
        cx: &mut Context<BenchView>,
    ) {
        let id = SessionId::new(console_feed::SESSION);
        let console = self.console.clone();
        console.update(cx, |console, cx| {
            console.attach(
                id.clone(),
                SessionKind::Game,
                console_feed::SESSION.into(),
                cx,
            );
        });
        cx.spawn_in(window, async move |view, cx| {
            let mut feed = feed;
            while let Some(update) = feed.next().await {
                let exited = matches!(update, SessionUpdate::Exited { .. });
                let delivered = view.update(cx, |view: &mut BenchView, cx| {
                    console.update(cx, |console, cx| console.update(&id, update, cx));
                    if exited {
                        report_ring(&console, &id, cx);
                        view.apply(Update::ReplayComplete);
                        cx.notify();
                    }
                });
                if delivered.is_err() || exited {
                    return;
                }
            }
        })
        .detach();
    }
}

/// Appends what is still queued and reports the ring's lines, bytes and every line it took.
fn report_ring(console: &Entity<Console>, id: &SessionId, cx: &App) {
    match console.read(cx).log(id) {
        Some(ring) => {
            ring.flush();
            let (lines, bytes, evicted) =
                ring.read(|ring| (ring.len(), ring.bytes(), ring.evicted()));
            bench::console_ring(
                lines,
                bytes,
                u64::try_from(lines).map_or(u64::MAX, |kept| kept + evicted),
            );
        }
        None => bench::console_ring_missing(),
    }
}
