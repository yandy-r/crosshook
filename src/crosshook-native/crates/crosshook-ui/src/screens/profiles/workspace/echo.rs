//! The echo of the workspace's own rename over the profile event bus.
//!
//! `ProfileWriter::rename` publishes `Renamed { from }` for the new name, and
//! the editor's autosave machine answers that event by reloading the renamed
//! profile. The workspace already opens the renamed profile itself as soon as
//! the rename answers ([`super::ProfileWorkspaceView`]), so the echo would
//! only reload what was just loaded: a second `Loading` phase that disables
//! the actions bar exactly while the host is returning focus to Rename, and
//! the focus layer parks focus on a disabled control's neighbour. Whether the
//! echo arrives before or after the rename's answer depends on the order of
//! two runtime round trips (the bridge re-reads the profile to attach its
//! revision), and any extra editor work between them (the advisory lookups
//! YAN-2690 answers on load) can flip it.
//!
//! [`WithoutRenameEcho`] drops that one event. It only ever drops the first
//! event after one of the workspace's own successful renames, and only when
//! that event is exactly that rename; an outside rename (another window, the
//! CLI) still reaches the machine untouched.

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::profile::autosave::{ExternalChange, ProfileChangeKind};

use crate::bridge::EventSource;

/// The rename the workspace just performed and expects to hear back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RenameEcho {
    /// The previous name.
    pub(super) from: String,
    /// The new name.
    pub(super) to: String,
}

/// Where the workspace notes its own rename; the stream takes it once.
#[derive(Default)]
pub(super) struct RenameEchoes(RefCell<Option<RenameEcho>>);

impl RenameEchoes {
    /// Notes that `from` was just renamed to `to` by this workspace.
    pub(super) fn expect(&self, from: &str, to: &str) {
        *self.0.borrow_mut() = Some(RenameEcho {
            from: from.to_owned(),
            to: to.to_owned(),
        });
    }

    /// The rename noted and not yet heard back, if any (tests).
    #[cfg(feature = "test-support")]
    pub(super) fn pending(&self) -> Option<RenameEcho> {
        self.0.borrow().clone()
    }

    fn take(&self) -> Option<RenameEcho> {
        self.0.borrow_mut().take()
    }
}

/// Whether `change` is the echo of `echo`: the rename of `from`, heard for `to`.
fn is_echo(change: &ExternalChange, echo: &RenameEcho) -> bool {
    matches!(&change.reason, ProfileChangeKind::Renamed { from } if *from == echo.from)
        && change.profile_name.as_deref() == Some(echo.to.as_str())
}

/// `changes` without the echo of the workspace's own rename.
pub(super) struct WithoutRenameEcho<S> {
    changes: S,
    echoes: Rc<RenameEchoes>,
}

impl<S> WithoutRenameEcho<S> {
    pub(super) fn new(changes: S, echoes: Rc<RenameEchoes>) -> Self {
        Self { changes, echoes }
    }
}

impl<S: EventSource<Item = ExternalChange>> EventSource for WithoutRenameEcho<S> {
    type Item = ExternalChange;

    async fn next(&mut self) -> Option<ExternalChange> {
        loop {
            let change = self.changes.next().await?;
            // The first event after a rename is its echo, or it is not: the
            // note is spent either way, so a lost echo never drops a later,
            // unrelated rename.
            match self.echoes.take() {
                Some(echo) if is_echo(&change, &echo) => continue,
                _ => return Some(change),
            }
        }
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use std::future::ready;
    use std::task::{Context, Poll, Waker};

    use super::*;

    /// A source over fixed changes.
    struct Fixed(std::collections::VecDeque<ExternalChange>);

    impl EventSource for Fixed {
        type Item = ExternalChange;

        async fn next(&mut self) -> Option<ExternalChange> {
            ready(self.0.pop_front()).await
        }
    }

    fn renamed(from: &str, to: &str) -> ExternalChange {
        ExternalChange {
            profile_name: Some(to.to_owned()),
            reason: ProfileChangeKind::Renamed {
                from: from.to_owned(),
            },
            revision: None,
            origin_save_id: None,
        }
    }

    fn saved(name: &str) -> ExternalChange {
        ExternalChange {
            profile_name: Some(name.to_owned()),
            reason: ProfileChangeKind::Saved,
            revision: None,
            origin_save_id: None,
        }
    }

    /// Polls one of the source's futures, which are ready at once.
    fn poll_ready<F: std::future::Future>(future: &mut std::pin::Pin<Box<F>>) -> F::Output {
        let waker = Waker::noop();
        match future.as_mut().poll(&mut Context::from_waker(waker)) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("the fixed source answers at once"),
        }
    }

    /// Everything `source` yields.
    fn drain(mut source: impl EventSource<Item = ExternalChange>) -> Vec<ExternalChange> {
        let mut out = Vec::new();
        loop {
            let mut next = Box::pin(source.next());
            match poll_ready(&mut next) {
                Some(change) => out.push(change),
                None => return out,
            }
        }
    }

    #[test]
    fn the_echo_of_the_own_rename_is_dropped_and_everything_else_passes() {
        let echoes = Rc::new(RenameEchoes::default());
        echoes.expect("Alpha", "Beta");
        assert_eq!(
            echoes.pending(),
            Some(RenameEcho {
                from: "Alpha".to_owned(),
                to: "Beta".to_owned()
            })
        );
        let source = Fixed([renamed("Alpha", "Beta"), saved("Beta")].into());
        let heard = drain(WithoutRenameEcho::new(source, echoes.clone()));
        assert_eq!(heard, [saved("Beta")]);
        assert!(echoes.pending().is_none(), "spent");
    }

    #[test]
    fn without_a_note_or_with_another_first_event_nothing_is_dropped() {
        // No rename of ours: an outside rename passes untouched.
        let echoes = Rc::new(RenameEchoes::default());
        let source = Fixed([renamed("Alpha", "Beta")].into());
        assert_eq!(
            drain(WithoutRenameEcho::new(source, echoes.clone())),
            [renamed("Alpha", "Beta")]
        );

        // A different first event spends the best-effort note and passes. If
        // the real echo arrives later it is allowed through: an intervening
        // event can defeat the optimization, but no later event is dropped.
        echoes.expect("Alpha", "Beta");
        let source = Fixed([saved("Gamma"), renamed("Alpha", "Beta")].into());
        assert_eq!(
            drain(WithoutRenameEcho::new(source, echoes.clone())),
            [saved("Gamma"), renamed("Alpha", "Beta")]
        );
        assert!(echoes.pending().is_none());

        // The same source under another name is not the echo.
        echoes.expect("Alpha", "Beta");
        let source = Fixed([renamed("Alpha", "Gamma")].into());
        assert_eq!(
            drain(WithoutRenameEcho::new(source, echoes.clone())),
            [renamed("Alpha", "Gamma")]
        );
    }
}
