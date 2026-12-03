//! The ProtonDB overwrite confirmation as a modal over the real overlays: a
//! conflict opens it listing the keys, Cancel and Escape leave the profile
//! untouched, "Apply selected changes" applies only the chosen keys, an apply
//! without conflicts never opens it, and without overlays nothing is applied.

use crosshook_view_model::launch::options::protondb::OverwriteResolution;
use crosshook_view_model::launch::options::LaunchSubTab;
use crosshook_view_model::launch::LaunchMethod;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::Overlays;
use crosshook_widgets::protondb::{choice_suffix, CANCEL, CONFIRM};
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, Window,
};

use super::protondb::{group, ready, status, with_app};
use super::{env_record, host, record, Fake};
use crate::screens::launch::subtabs::protondb_card::overwrite::NOT_CONFIRMED;
use crate::screens::launch::subtabs::{LaunchSubTabs, ProtonDbCard};
use crate::testing::Simulator;

/// Hero Detail's arrangement: the sub-tabs in a focus layer, the overlays above.
struct Harness {
    focus: FocusLayer,
    tabs: Entity<LaunchSubTabs>,
    overlays: Overlays,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let body = LaunchSubTabs::build(&self.tabs, &mut self.focus, window, cx);
        let mut root = div().size_full().child(body);
        if let Some(layers) = self.overlays.render(&mut self.focus, window, cx) {
            root = root.child(layers);
        }
        let root = self.focus.install(root, |h: &mut Harness| &mut h.focus, cx);
        self.overlays.install(root, cx)
    }
}

struct Page {
    sim: Simulator,
    tabs: Entity<LaunchSubTabs>,
    card: Entity<ProtonDbCard>,
    overlays: Overlays,
}

impl Page {
    fn depth(&self, cx: &mut TestAppContext) -> usize {
        cx.read(|cx| self.overlays.depth(cx))
    }

    fn pending(&self, cx: &mut TestAppContext) -> bool {
        self.card
            .read_with(cx, |card, _| card.state().pending_overwrite().is_some())
    }

    /// The element id of control `suffix` in the open modal.
    fn in_modal(&self, suffix: &str, cx: &mut TestAppContext) -> String {
        let id = self
            .card
            .read_with(cx, |card, _| card.overwrite_modal())
            .expect("the confirmation modal is open");
        format!("overlay.{}.{suffix}", id.get())
    }

    fn click_in_modal(&self, suffix: &str, cx: &mut TestAppContext) {
        let id = self.in_modal(suffix, cx);
        self.sim.click(cx, id);
        cx.run_until_parked();
        self.sim.render(cx);
    }
}

/// Alpha (a Proton profile with App ID 620 and the variables `A` and `B` set
/// to "old") on the Environment tab, with a ProtonDB group suggesting new values
/// for both, drawn in a window with overlays when `with_overlays`.
fn page(fake: &Fake, with_overlays: bool, cx: &mut TestAppContext) -> Page {
    fake.0
        .borrow_mut()
        .records
        .insert("alpha".into(), record(&[("A", "old"), ("B", "old")]));
    fake.0.borrow_mut().lookup = Some(ready(vec![group("g", &[("A", "new"), ("B", "new")])]));
    let fake = fake.clone();
    let (sim, view) = crate::testing::open_at(cx, (960., 2400.), move |window, cx| {
        let overlays = Overlays::new(cx);
        let host = super::super::LaunchOptionsHost {
            overlays: with_overlays.then(|| overlays.clone()),
            ..host(&fake)
        };
        let tabs = cx.new(|cx| LaunchSubTabs::new(host, cx));
        cx.new(|cx| {
            overlays.attach(window, cx, |h: &mut Harness| &mut h.focus);
            cx.observe(&tabs, |_, _, cx| cx.notify()).detach();
            Harness {
                focus: FocusLayer::new("launch", cx),
                tabs,
                overlays,
            }
        })
    })
    .expect("window");
    let (tabs, overlays) = view.read_with(cx, |h, _| (h.tabs.clone(), h.overlays.clone()));
    tabs.update(cx, |t, cx| {
        t.sync_profile(with_app("alpha", LaunchMethod::ProtonRun, " 620 "), cx);
        t.select(LaunchSubTab::Environment, cx);
    });
    cx.run_until_parked();
    sim.render(cx);
    let card = tabs.read_with(cx, |t, _| t.protondb().cloned().expect("card"));
    Page {
        sim,
        tabs,
        card,
        overlays,
    }
}

/// Flushes every pending write, lets the app settle, and asserts that nothing reached the
/// profile: no Environment write, no checked accept, no optimization write.
fn assert_nothing_written(fake: &Fake, page: &Page, cx: &mut TestAppContext) {
    page.tabs.update(cx, LaunchSubTabs::flush);
    cx.run_until_parked();
    let backend = fake.0.borrow();
    assert!(
        backend.saves.is_empty(),
        "environment writes: {:?}",
        backend.saves
    );
    assert!(backend.accepts.is_empty(), "accepts: {:?}", backend.accepts);
    assert!(
        backend.optimization_saves.is_empty(),
        "optimization writes: {:?}",
        backend.optimization_saves
    );
}

const APPLY_GROUP: &str = "launch.options.protondb.group.0.apply";

#[gpui::test]
fn a_conflict_opens_the_modal_listing_the_keys_and_nothing_is_applied(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let page = page(&fake, true, cx);
    assert_eq!(page.depth(cx), 0);
    page.sim.click(cx, APPLY_GROUP);
    cx.run_until_parked();
    page.sim.render(cx);
    assert!(page.pending(cx));
    assert_eq!(page.depth(cx), 1, "the confirmation is a modal");
    for selector in [
        "code:A",
        "Current: old",
        "Suggested: new",
        "code:B",
        "Confirm conflicting environment-variable updates",
    ] {
        assert!(page.sim.drawn(cx, selector).is_some(), "{selector}");
    }
    assert_nothing_written(&fake, &page, cx);
    let dialog = page.sim.find(cx, "launch.options.protondb.overwrite");
    assert_eq!(dialog.role(), Some(gpui::Role::Group));
}

#[gpui::test]
fn cancel_closes_the_modal_and_leaves_the_profile_untouched(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let page = page(&fake, true, cx);
    page.sim.click(cx, APPLY_GROUP);
    page.sim.render(cx);
    page.click_in_modal(CANCEL, cx);
    assert_eq!(page.depth(cx), 0);
    assert!(!page.pending(cx));
    assert!(
        page.sim
            .try_find(cx, "launch.options.protondb.overwrite")
            .is_none(),
        "no confirmation is left drawn inline"
    );
    assert_nothing_written(&fake, &page, cx);
    assert_eq!(
        fake.0.borrow().records.get("alpha"),
        Some(&record(&[("A", "old"), ("B", "old")])),
        "the stored profile is untouched"
    );
    assert_eq!(
        env_record(&page.tabs, cx),
        Some(record(&[("A", "old"), ("B", "old")]))
    );
    // The card is usable again.
    page.sim.click(cx, APPLY_GROUP);
    page.sim.render(cx);
    assert_eq!(page.depth(cx), 1);
}

#[gpui::test]
fn escape_cancels_like_the_button(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let page = page(&fake, true, cx);
    page.sim.click(cx, APPLY_GROUP);
    page.sim.render(cx);
    assert_eq!(page.depth(cx), 1);
    page.sim.tap_key(cx, "escape");
    cx.run_until_parked();
    page.sim.render(cx);
    assert_eq!(page.depth(cx), 0);
    assert!(!page.pending(cx), "dismissing is cancelling");
    assert_nothing_written(&fake, &page, cx);
}

#[gpui::test]
fn apply_selected_changes_applies_only_the_chosen_keys(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let page = page(&fake, true, cx);
    page.sim.click(cx, APPLY_GROUP);
    page.sim.render(cx);
    page.click_in_modal(&choice_suffix(1, OverwriteResolution::UseSuggestion), cx);
    assert_eq!(page.depth(cx), 1, "a choice keeps the modal open");
    page.click_in_modal(CONFIRM, cx);
    assert_eq!(page.depth(cx), 0, "the modal closes on confirm");
    page.tabs.update(cx, LaunchSubTabs::flush);
    cx.run_until_parked();
    assert_eq!(
        fake.0.borrow().saves.last().cloned(),
        Some(("alpha".to_owned(), record(&[("A", "old"), ("B", "new")])))
    );
    assert_eq!(
        status(&page.card, cx).as_deref(),
        Some("Applied 1 env var.")
    );
}

#[gpui::test]
fn an_apply_without_conflicts_never_opens_the_modal(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let page = page(&fake, true, cx);
    fake.0
        .borrow_mut()
        .records
        .insert("alpha".into(), record(&[]));
    // Reload so the Environment tab holds the empty record.
    page.tabs.update(cx, |t, cx| {
        t.sync_profile(with_app("beta", LaunchMethod::ProtonRun, "620"), cx);
        t.sync_profile(with_app("alpha", LaunchMethod::ProtonRun, "620"), cx);
        t.select(LaunchSubTab::Environment, cx);
    });
    cx.run_until_parked();
    page.sim.render(cx);
    page.sim.click(cx, APPLY_GROUP);
    cx.run_until_parked();
    assert_eq!(page.depth(cx), 0);
    page.tabs.update(cx, LaunchSubTabs::flush);
    cx.run_until_parked();
    assert_eq!(
        fake.0.borrow().saves.last().cloned(),
        Some(("alpha".to_owned(), record(&[("A", "new"), ("B", "new")])))
    );
}

#[gpui::test]
fn a_profile_switch_closes_the_modal_without_applying(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let page = page(&fake, true, cx);
    page.sim.click(cx, APPLY_GROUP);
    page.sim.render(cx);
    assert_eq!(page.depth(cx), 1);
    page.tabs.update(cx, |t, cx| {
        t.sync_profile(with_app("beta", LaunchMethod::ProtonRun, "620"), cx);
    });
    cx.run_until_parked();
    page.sim.render(cx);
    assert_eq!(page.depth(cx), 0);
    assert!(!page.pending(cx));
    // A late "Apply selected changes" has nothing to confirm.
    page.tabs.update(cx, LaunchSubTabs::protondb_confirm);
    assert_nothing_written(&fake, &page, cx);
}

#[gpui::test]
fn without_overlays_a_conflict_is_declined_and_nothing_is_applied(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let page = page(&fake, false, cx);
    page.sim.click(cx, APPLY_GROUP);
    cx.run_until_parked();
    page.sim.render(cx);
    assert!(!page.pending(cx), "the unshowable confirmation is dropped");
    assert_eq!(status(&page.card, cx).as_deref(), Some(NOT_CONFIRMED));
    assert_nothing_written(&fake, &page, cx);
    assert_eq!(
        env_record(&page.tabs, cx),
        Some(record(&[("A", "old"), ("B", "old")]))
    );
}

/// Opens the modal with Apply on the group.
fn open_modal(page: &Page, cx: &mut TestAppContext) {
    page.sim.click(cx, APPLY_GROUP);
    cx.run_until_parked();
    page.sim.render(cx);
    assert_eq!(page.depth(cx), 1, "the confirmation is open");
}

#[gpui::test]
fn hiding_the_card_closes_the_modal_without_applying(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let page = page(&fake, true, cx);
    open_modal(&page, cx);
    // The profile stops being a Proton one: the card is hidden.
    page.tabs.update(cx, |t, cx| {
        t.sync_profile(with_app("alpha", LaunchMethod::Native, "620"), cx);
    });
    cx.run_until_parked();
    page.sim.render(cx);
    assert_eq!(page.depth(cx), 0);
    assert!(!page.pending(cx));
    assert_nothing_written(&fake, &page, cx);
}

#[gpui::test]
fn another_app_id_closes_the_modal_without_applying(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let page = page(&fake, true, cx);
    open_modal(&page, cx);
    page.tabs.update(cx, |t, cx| {
        t.sync_profile(with_app("alpha", LaunchMethod::ProtonRun, "730"), cx);
    });
    cx.run_until_parked();
    page.sim.render(cx);
    assert_eq!(page.depth(cx), 0);
    assert!(!page.pending(cx));
    assert_nothing_written(&fake, &page, cx);
}

#[gpui::test]
fn syncing_again_while_the_modal_is_open_opens_no_second_modal(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let page = page(&fake, true, cx);
    open_modal(&page, cx);
    let first = page.card.read_with(cx, |card, _| card.overwrite_modal());
    page.tabs.update(cx, LaunchSubTabs::sync_protondb_modal);
    page.card.update(cx, |_, cx| cx.notify());
    page.tabs.update(cx, LaunchSubTabs::sync_protondb_modal);
    cx.run_until_parked();
    page.sim.render(cx);
    assert_eq!(page.depth(cx), 1);
    assert_eq!(
        page.card.read_with(cx, |card, _| card.overwrite_modal()),
        first,
        "the same modal"
    );
}

#[gpui::test]
fn a_dismissal_that_raced_a_card_change_cancels_instead_of_reopening(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let page = page(&fake, true, cx);
    open_modal(&page, cx);
    // The modal goes away under the card (as Escape does) and the card changes before
    // the modal's own dismiss handler reaches it.
    let id = page
        .card
        .read_with(cx, |card, _| card.overwrite_modal())
        .expect("open");
    cx.update(|cx| page.overlays.close(id, cx));
    page.tabs.update(cx, LaunchSubTabs::sync_protondb_modal);
    cx.run_until_parked();
    page.sim.render(cx);
    assert_eq!(page.depth(cx), 0, "no second modal");
    assert!(
        !page.pending(cx),
        "the dismissal cancelled the confirmation"
    );
    assert_nothing_written(&fake, &page, cx);
}

#[gpui::test]
fn closing_the_modal_leaves_another_overlay_above_it_alone(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let page = page(&fake, true, cx);
    open_modal(&page, cx);
    // Another dialog opens on top of the confirmation.
    let above = cx.update(|cx| {
        page.overlays.open_modal(
            crosshook_widgets::overlay::ModalSpec::new("Another dialog"),
            |_, _, _, _| gpui::div().into_any_element(),
            cx,
        )
    });
    let above = above.expect("room for a second modal");
    page.tabs.update(cx, LaunchSubTabs::protondb_cancel);
    cx.run_until_parked();
    assert!(!page.pending(cx));
    assert!(
        cx.read(|cx| page.overlays.is_open(above, cx)),
        "the other overlay was not closed with the confirmation"
    );
    // Once the dialog above goes, the obsolete confirmation goes too.
    cx.update(|cx| page.overlays.close(above, cx));
    cx.run_until_parked();
    assert_eq!(
        cx.read(|cx| page.overlays.depth(cx)),
        0,
        "the forgotten confirmation closed itself once it was on top"
    );
    assert_nothing_written(&fake, &page, cx);
}

#[gpui::test]
fn releasing_the_sub_tabs_closes_the_modal(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let Page {
        sim,
        tabs,
        card,
        overlays,
    } = page(&fake, true, cx);
    sim.click(cx, APPLY_GROUP);
    cx.run_until_parked();
    assert_eq!(cx.read(|cx| overlays.depth(cx)), 1);
    // The window (and with it the harness that holds the tabs) goes away.
    cx.update_window(sim.window(), |_, window, _| window.remove_window())
        .expect("window");
    drop((card, tabs));
    // Dropped entities are released when the app next flushes its effects.
    cx.update(|_| {});
    cx.run_until_parked();
    assert_eq!(cx.read(|cx| overlays.depth(cx)), 0);
    assert!(fake.0.borrow().saves.is_empty());
}

#[gpui::test]
fn confirm_is_inert_end_to_end_while_the_profile_cannot_be_edited(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let page = page(&fake, true, cx);
    open_modal(&page, cx);
    // The Environment tab moves to another profile while the confirmation is open.
    let environment = page.tabs.read_with(cx, |t, _| t.environment().clone());
    environment.update(cx, |env, cx| {
        env.sync_profile(Some(("beta".to_owned(), LaunchMethod::ProtonRun)), cx);
    });
    cx.run_until_parked();
    page.sim.render(cx);
    assert!(!page.tabs.read_with(cx, LaunchSubTabs::protondb_editable));
    assert_eq!(page.depth(cx), 1);
    page.click_in_modal(CONFIRM, cx);
    assert_eq!(page.depth(cx), 1, "the disabled button did nothing");
    assert!(page.pending(cx));
    assert_nothing_written(&fake, &page, cx);
    // Even a programmatic confirm applies nothing: the flow checks again.
    page.tabs.update(cx, LaunchSubTabs::protondb_confirm);
    cx.run_until_parked();
    assert_nothing_written(&fake, &page, cx);
    assert_eq!(
        status(&page.card, cx).as_deref(),
        Some(super::super::protondb_flow::NOT_READY)
    );
}
