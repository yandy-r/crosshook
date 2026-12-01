//! The answer to a confirm dialog: a future that resolves to a `bool`.
//!
//! [`Confirmation`] is the caller's half and [`Resolver`] the host's. They share one slot, so no
//! channel or `futures` crate is needed. Every path except an explicit `resolve(true)` ends in
//! `false`: an unresolved [`Resolver`] resolves `false` when it is dropped (the host went away,
//! the window closed), so a destructive action never runs by default.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context as TaskContext, Poll, Waker};

use super::DismissReason;

/// The answer and close reason of a confirm or alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DialogOutcome {
    pub answer: bool,
    pub reason: DismissReason,
}

#[derive(Debug, Default)]
struct Slot {
    value: Option<DialogOutcome>,
    waker: Option<Waker>,
}

/// Resolves to `true` only when the user armed and pressed the affirmative button.
#[derive(Debug)]
#[must_use = "the dialog opens either way; await this to learn the answer"]
pub struct Confirmation {
    slot: Rc<RefCell<Slot>>,
}

/// The host's half of a [`Confirmation`].
#[derive(Debug)]
pub struct Resolver {
    slot: Rc<RefCell<Slot>>,
}

/// A linked [`Confirmation`] and [`Resolver`].
pub fn pair() -> (Confirmation, Resolver) {
    let slot = Rc::new(RefCell::new(Slot::default()));
    (
        Confirmation {
            slot: Rc::clone(&slot),
        },
        Resolver { slot },
    )
}

impl Resolver {
    /// Answers the confirmation and wakes its awaiter. The first answer wins; this consumes the
    /// resolver, so a second answer from the same handle cannot happen.
    pub fn resolve(self, answer: bool) {
        self.answer(DialogOutcome {
            answer,
            reason: DismissReason::Action,
        });
    }

    pub(super) fn resolve_with_reason(self, outcome: DialogOutcome) {
        self.answer(outcome);
    }

    fn answer(&self, outcome: DialogOutcome) {
        let waker = {
            let mut slot = self.slot.borrow_mut();
            if slot.value.is_some() {
                return;
            }
            slot.value = Some(outcome);
            slot.waker.take()
        };
        // Woken after the borrow ends, so a waker that polls inline can read the answer.
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl Drop for Resolver {
    fn drop(&mut self) {
        // A no-op when `resolve` already answered; otherwise fail closed.
        self.answer(DialogOutcome {
            answer: false,
            reason: DismissReason::Programmatic,
        });
    }
}

impl Confirmation {
    /// Waits for the answer and close reason. Failure to open and host disposal both report
    /// a programmatic close and a negative answer.
    pub async fn with_reason(self) -> DialogOutcome {
        std::future::poll_fn(|cx| self.poll_outcome(cx)).await
    }

    fn poll_outcome(&self, cx: &mut TaskContext<'_>) -> Poll<DialogOutcome> {
        let mut slot = self.slot.borrow_mut();
        match slot.value {
            Some(answer) => Poll::Ready(answer),
            None => {
                slot.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

impl Future for Confirmation {
    type Output = bool;

    fn poll(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<bool> {
        self.poll_outcome(cx).map(|outcome| outcome.answer)
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use super::{pair, DialogOutcome, DismissReason};

    fn poll<F: Future>(future: &mut std::pin::Pin<&mut F>) -> Poll<F::Output> {
        future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
    }

    #[test]
    fn it_stays_pending_until_resolved() {
        let (confirmation, resolver) = pair();
        let mut confirmation = pin!(confirmation);
        assert_eq!(poll(&mut confirmation), Poll::Pending);
        resolver.resolve(true);
        assert_eq!(poll(&mut confirmation), Poll::Ready(true));
    }

    #[test]
    fn resolving_false_gives_false() {
        let (confirmation, resolver) = pair();
        let mut confirmation = pin!(confirmation);
        resolver.resolve(false);
        assert_eq!(poll(&mut confirmation), Poll::Ready(false));
    }

    #[test]
    fn dropping_an_unresolved_resolver_gives_false() {
        let (confirmation, resolver) = pair();
        let mut confirmation = pin!(confirmation);
        assert_eq!(poll(&mut confirmation), Poll::Pending);
        drop(resolver);
        assert_eq!(poll(&mut confirmation), Poll::Ready(false));
    }

    #[test]
    fn the_first_resolution_wins() {
        let (confirmation, resolver) = pair();
        let mut confirmation = pin!(confirmation);
        resolver.answer(DialogOutcome {
            answer: true,
            reason: DismissReason::Action,
        });
        resolver.answer(DialogOutcome {
            answer: false,
            reason: DismissReason::Cancel,
        });
        assert_eq!(poll(&mut confirmation), Poll::Ready(true));
        // The drop after a `true` answer must not flip it either.
        drop(resolver);
        assert_eq!(poll(&mut confirmation), Poll::Ready(true));
    }

    #[test]
    fn resolving_wakes_the_registered_waker() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use std::task::Wake;

        struct Counter(AtomicUsize);
        impl Wake for Counter {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }

        let counter = Arc::new(Counter(AtomicUsize::new(0)));
        let waker = Waker::from(Arc::clone(&counter));
        let (confirmation, resolver) = pair();
        let mut confirmation = pin!(confirmation);
        assert_eq!(
            confirmation.as_mut().poll(&mut Context::from_waker(&waker)),
            Poll::Pending
        );
        resolver.resolve(true);
        assert_eq!(
            counter.0.load(Ordering::SeqCst),
            1,
            "the awaiter is woken once"
        );
    }
}
