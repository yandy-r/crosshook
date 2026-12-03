//! A launch waits for the launch options' pending writes (M3-08).

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::launch::LaunchAction;
use gpui::App;

use super::{open, PROFILE};

type Continuation = Rc<dyn Fn(bool, &mut App)>;

#[gpui::test]
fn a_launch_starts_only_after_pending_option_writes_settle(cx: &mut gpui::TestAppContext) {
    let mut o = open(cx);
    let waiting: Rc<RefCell<Vec<Continuation>>> = Rc::default();
    let sink = waiting.clone();
    o.flow.update(o.cx, |flow, _| {
        flow.set_before_launch(Rc::new(move |then, _| sink.borrow_mut().push(then)));
    });
    let before = o.fake.calls().len();
    o.launch(LaunchAction::Game);
    assert_eq!(
        o.fake.calls().len(),
        before,
        "nothing runs while writes are pending"
    );

    // A failed write launches nothing.
    let failed = waiting.borrow_mut().pop().expect("the launch waits");
    o.cx.update(|_, cx| failed(false, cx));
    o.cx.run_until_parked();
    assert_eq!(o.fake.calls().len(), before);

    o.launch(LaunchAction::Game);
    let settled = waiting.borrow_mut().pop().expect("the launch waits");
    o.cx.update(|_, cx| settled(true, cx));
    o.cx.run_until_parked();
    assert!(o.fake.calls().contains(&format!("start {PROFILE} Game")));
}
