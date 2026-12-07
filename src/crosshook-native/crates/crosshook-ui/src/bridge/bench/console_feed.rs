//! G8 `console_throughput` (YAN-2718): the go-started log replay delivered to the production
//! console as a launch session's [`SessionFeed`], so the bench drives the same path a real
//! launch does.
//!
//! The replay hands the feed one line at a time; the feed coalesces whatever arrived since the
//! console last read it into one [`LogUpdate::Lines`] batch, as the app's log tail does, and ends
//! with [`SessionUpdate::Exited`] after the last line, as a real session stream does.

use std::collections::VecDeque;
use std::sync::OnceLock;

use crosshook_app::bench;
use futures_util::{stream, StreamExt as _};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use crate::bridge::{LogUpdate, SessionFeed, SessionUpdate};

/// The allowlisted scenario token.
pub(crate) const CONSOLE_THROUGHPUT: &str = "console_throughput";
/// The bench session's id and profile label in the console.
pub(crate) const SESSION: &str = "bench";
/// Most replay items one feed read takes; bounds a batch after a long UI stall.
const MAX_BATCH: usize = 4096;

enum Item {
    Line(String),
    Done,
}

static FEED: OnceLock<UnboundedSender<Item>> = OnceLock::new();

/// Whether this process runs the native `console_throughput` probe.
pub(crate) fn active() -> bool {
    bench::active_scenario().is_some_and(|scenario| scenario.name == CONSOLE_THROUGHPUT)
}

/// The bench session's feed; call once, before READY can start the replay.
pub(crate) fn session_feed() -> anyhow::Result<SessionFeed> {
    let (sender, receiver) = mpsc::unbounded_channel();
    anyhow::ensure!(
        FEED.set(sender).is_ok(),
        "BENCH_ERROR: console feed already started"
    );
    Ok(feed(receiver))
}

/// Hands one replayed line to the feed; `false` once the console stopped reading.
pub(crate) fn send_line(line: String) -> bool {
    FEED.get()
        .is_some_and(|feed| feed.send(Item::Line(line)).is_ok())
}

/// Ends the bench session after the replay's last line.
pub(crate) fn finish() {
    if let Some(feed) = FEED.get() {
        let _ = feed.send(Item::Done);
    }
}

fn feed(receiver: UnboundedReceiver<Item>) -> SessionFeed {
    let state = (receiver, VecDeque::new(), false);
    SessionFeed::new(
        stream::unfold(state, |(mut receiver, mut ready, mut done)| async move {
            while ready.is_empty() && !done {
                let mut items = Vec::new();
                if receiver.recv_many(&mut items, MAX_BATCH).await == 0 {
                    return None;
                }
                done = coalesce(items, &mut ready);
            }
            ready
                .pop_front()
                .map(|update| (update, (receiver, ready, done)))
        })
        .boxed_local(),
    )
}

/// Appends the updates of `items` to `ready`: one batch of their lines, then the exit when the
/// replay finished. Returns whether it did.
fn coalesce(items: Vec<Item>, ready: &mut VecDeque<SessionUpdate>) -> bool {
    let mut lines = Vec::new();
    let mut done = false;
    for item in items {
        match item {
            Item::Line(line) if !done => lines.push(line),
            Item::Line(_) => {}
            Item::Done => done = true,
        }
    }
    if !lines.is_empty() {
        ready.push_back(SessionUpdate::Log(LogUpdate::Lines(lines)));
    }
    if done {
        ready.push_back(SessionUpdate::Exited {
            code: Some(0),
            signal: None,
        });
    }
    done
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // #[tokio::test] drives the runtime from a test thread, never a UI thread
mod tests {
    use super::*;
    use crate::bridge::EventSource as _;

    fn lines(range: std::ops::Range<usize>) -> Vec<String> {
        range.map(|i| format!("line {i}")).collect()
    }

    #[tokio::test]
    async fn lines_that_arrive_together_reach_the_console_as_one_batch_then_the_exit() {
        let (sender, receiver) = mpsc::unbounded_channel();
        let mut feed = feed(receiver);
        for line in lines(0..3) {
            sender.send(Item::Line(line)).unwrap();
        }
        assert_eq!(
            feed.next().await,
            Some(SessionUpdate::Log(LogUpdate::Lines(lines(0..3))))
        );
        sender.send(Item::Line("line 3".into())).unwrap();
        sender.send(Item::Done).unwrap();
        sender.send(Item::Line("late".into())).unwrap();
        assert_eq!(
            feed.next().await,
            Some(SessionUpdate::Log(LogUpdate::Lines(lines(3..4))))
        );
        assert_eq!(
            feed.next().await,
            Some(SessionUpdate::Exited {
                code: Some(0),
                signal: None
            })
        );
        assert_eq!(feed.next().await, None, "the exit is the last update");
    }

    #[tokio::test]
    async fn a_batch_is_bounded_and_a_closed_replay_ends_the_feed() {
        let (sender, receiver) = mpsc::unbounded_channel();
        let mut feed = feed(receiver);
        for line in lines(0..MAX_BATCH + 1) {
            sender.send(Item::Line(line)).unwrap();
        }
        drop(sender);
        let Some(SessionUpdate::Log(LogUpdate::Lines(first))) = feed.next().await else {
            panic!("a line batch");
        };
        assert_eq!(first.len(), MAX_BATCH);
        assert_eq!(
            feed.next().await,
            Some(SessionUpdate::Log(LogUpdate::Lines(lines(
                MAX_BATCH..MAX_BATCH + 1
            ))))
        );
        assert_eq!(feed.next().await, None);
    }
}
