//! Executing `crosshook-view-model` effects.
//!
//! [`dispatch`] reduces one intent on the foreground thread (timed by the
//! stall detector), notifies the view so the new state renders in the same
//! frame, then runs each returned effect through an [`EffectRunner`] off the
//! foreground thread and feeds the resulting intent back with another
//! `dispatch`. Optimistic updates fall out of this: a view-model changes its
//! state in `reduce` before the effect runs, and reverts when the failure
//! intent comes back (see the Library favorite toggle).

use std::rc::Rc;

use crosshook_view_model::ViewModel;
use gpui::Context;

use super::call::{call, LocalFuture};
use super::stall;

/// Runs one view-model's effects. The returned future is awaited on the
/// foreground thread, so any blocking or I/O work inside it must go through
/// the app runtime. `None` means there is nothing to feed back (e.g. the app
/// is shutting down).
pub trait EffectRunner<M: ViewModel>: 'static {
    /// Executes `effect` and resolves to the intent that answers it.
    fn run(&self, effect: M::Effect) -> LocalFuture<Option<M::Intent>>;
}

/// Reduces `intent` on the view's model (picked by `model`) and runs the
/// effects it returns with `runner`, feeding each answer back.
pub fn dispatch<V, M, R>(
    view: &mut V,
    intent: M::Intent,
    model: fn(&mut V) -> &mut M,
    runner: &Rc<R>,
    cx: &mut Context<V>,
) where
    V: 'static,
    M: ViewModel + 'static,
    M::Intent: 'static,
    R: EffectRunner<M> + ?Sized,
{
    dispatch_observed(view, intent, model, |_, _| {}, runner, cx);
}

/// [`dispatch`] that also runs `observe` after every reduce, the first and
/// each one answering an effect, so a view can react to state changes that
/// arrive from services (the profile editor's autosave does).
pub fn dispatch_observed<V, M, R>(
    view: &mut V,
    intent: M::Intent,
    model: fn(&mut V) -> &mut M,
    observe: fn(&mut V, &mut Context<V>),
    runner: &Rc<R>,
    cx: &mut Context<V>,
) where
    V: 'static,
    M: ViewModel + 'static,
    M::Intent: 'static,
    R: EffectRunner<M> + ?Sized,
{
    let effects = stall::time_update(std::any::type_name::<M>(), || model(view).reduce(intent));
    cx.notify();
    observe(view, cx);
    for effect in effects {
        let next = runner.clone();
        call(cx, runner.run(effect), move |view, answer, cx| {
            if let Some(intent) = answer {
                dispatch_observed(view, intent, model, observe, &next, cx);
            }
        })
        .detach();
    }
}
