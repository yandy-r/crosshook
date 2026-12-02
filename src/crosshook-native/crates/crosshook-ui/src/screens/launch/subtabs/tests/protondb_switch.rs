//! The ProtonDB card across profile switches and failures: an accept or
//! apply lands on the profile it was made on, nothing is applied while a
//! switch waits, and a failed enable puts the replaced variables back.

use crosshook_view_model::launch::options::protondb::{
    Acceptance, CatalogEnvIndex, EnvVarSuggestion, OverwriteResolution, SuggestionSet,
    SuggestionStatus,
};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_widgets::form::KeyValueRow;
use gpui::TestAppContext;

use super::super::protondb_flow::NOT_READY;
use super::super::LaunchSubTabs;
use super::protondb::{flush, group, open, ready, status, with_app};
use super::{edit_rows, env_record, record, release, Fake};

fn winedebug() -> SuggestionSet {
    SuggestionSet {
        env_vars: vec![EnvVarSuggestion {
            key: "WINEDEBUG".into(),
            value: "-all".into(),
            status: SuggestionStatus::New,
            supporting_report_count: 3,
        }],
        ..SuggestionSet::default()
    }
}

#[gpui::test]
fn an_accept_clicked_before_a_switch_writes_to_the_profile_it_was_clicked_on(
    cx: &mut TestAppContext,
) {
    let fake = Fake::default();
    fake.0.borrow_mut().lookup = Some(ready(Vec::new()));
    fake.0.borrow_mut().suggestions = winedebug();
    let (tabs, card) = open(&fake, cx);
    // alpha's write is held, so the accept waits for it.
    fake.0.borrow_mut().hold = true;
    edit_rows(&tabs, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&tabs, vec![KeyValueRow::new("MINE", "1")], Some(0), cx);
    tabs.update(cx, |t, cx| {
        t.protondb_accept(
            Acceptance::EnvVar {
                key: "WINEDEBUG".into(),
                value: "-all".into(),
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(!fake.0.borrow().held.is_empty(), "alpha's write is held");
    assert!(
        fake.0.borrow().accepts.is_empty(),
        "the accept waits for the write"
    );
    // The user moves to beta, a profile of the same game.
    tabs.update(cx, |t, cx| {
        t.sync_profile(with_app("beta", LaunchMethod::ProtonRun, "620"), cx);
    });
    cx.run_until_parked();
    assert_eq!(
        card.read_with(cx, |card, _| card.profile().map(str::to_owned)),
        Some("beta".to_owned())
    );
    assert!(
        !card.read_with(cx, |card, _| card.state().accept_pending()),
        "beta starts without alpha's accept"
    );
    release(&fake, cx);
    let backend = fake.0.borrow();
    assert_eq!(
        backend.accepts,
        [(
            "alpha".to_owned(),
            Acceptance::EnvVar {
                key: "WINEDEBUG".into(),
                value: "-all".into(),
            }
        )],
        "alpha gets its accept, beta nothing"
    );
    drop(backend);
    assert_eq!(
        card.read_with(cx, |card, _| card.state().accept_error().map(str::to_owned)),
        None
    );
}

#[gpui::test]
fn nothing_is_applied_while_a_switch_waits_for_the_old_profile(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let suggested = group("g", &[("PROTON_LOG", "1")]);
    fake.0.borrow_mut().lookup = Some(ready(vec![suggested.clone()]));
    let (tabs, card) = open(&fake, cx);
    fake.0.borrow_mut().hold = true;
    edit_rows(&tabs, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&tabs, vec![KeyValueRow::new("MINE", "1")], Some(0), cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(with_app("beta", LaunchMethod::ProtonRun, "620"), cx);
    });
    cx.run_until_parked();
    assert!(!tabs.read_with(cx, LaunchSubTabs::protondb_editable));
    tabs.update(cx, |t, cx| t.protondb_apply(suggested, "g".into(), cx));
    cx.run_until_parked();
    assert_eq!(status(&card, cx).as_deref(), Some(NOT_READY));
    fake.0.borrow_mut().hold = false;
    release(&fake, cx);
    flush(&tabs, cx);
    assert_eq!(
        fake.0.borrow().saves,
        [("alpha".to_owned(), record(&[("MINE", "1")]))],
        "alpha keeps its own edit only"
    );
    assert!(tabs.read_with(cx, LaunchSubTabs::protondb_editable));
}

#[gpui::test]
fn a_profile_switch_closes_the_old_confirmation(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0
        .borrow_mut()
        .records
        .insert("alpha".into(), record(&[("A", "old")]));
    let (tabs, card) = open(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.protondb_apply(group("g", &[("A", "new")]), "g".into(), cx);
    });
    assert!(card.read_with(cx, |card, _| card.state().pending_overwrite().is_some()));
    tabs.update(cx, |t, cx| {
        t.sync_profile(with_app("beta", LaunchMethod::ProtonRun, "620"), cx);
    });
    cx.run_until_parked();
    assert!(card.read_with(cx, |card, _| card.state().pending_overwrite().is_none()));
    tabs.update(cx, LaunchSubTabs::protondb_confirm);
    flush(&tabs, cx);
    assert!(fake.0.borrow().saves.is_empty());
}

#[gpui::test]
fn a_failed_enable_puts_the_replaced_variables_back(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0.borrow_mut().catalog_env = CatalogEnvIndex::new([(
        "use_dxvk_async".to_owned(),
        vec![("DXVK_ASYNC".to_owned(), "1".to_owned())],
    )]);
    fake.0
        .borrow_mut()
        .records
        .insert("alpha".into(), record(&[("DXVK_ASYNC", "0")]));
    let (tabs, card) = open(&fake, cx);
    fake.0.borrow_mut().accept_error = Some("profile changed on disk".into());
    tabs.update(cx, |t, cx| {
        t.protondb_apply(
            group("g", &[("DXVK_ASYNC", "1"), ("PROTON_LOG", "1")]),
            "g".into(),
            cx,
        );
        t.protondb_resolve("DXVK_ASYNC", OverwriteResolution::UseSuggestion, cx);
        t.protondb_confirm(cx);
    });
    flush(&tabs, cx);
    flush(&tabs, cx);
    assert_eq!(
        env_record(&tabs, cx),
        Some(record(&[("DXVK_ASYNC", "0"), ("PROTON_LOG", "1")])),
        "the overwritten variable is back"
    );
    assert_eq!(
        fake.0.borrow().saves.last().cloned(),
        Some((
            "alpha".to_owned(),
            record(&[("DXVK_ASYNC", "0"), ("PROTON_LOG", "1")])
        ))
    );
    assert!(status(&card, cx)
        .is_some_and(|line| line.starts_with("Could not enable the suggested optimizations")));
}

#[gpui::test]
fn a_failed_enable_after_a_switch_restores_the_variables_on_the_old_profile(
    cx: &mut TestAppContext,
) {
    let fake = Fake::default();
    fake.0.borrow_mut().catalog_env = CatalogEnvIndex::new([(
        "use_dxvk_async".to_owned(),
        vec![("DXVK_ASYNC".to_owned(), "1".to_owned())],
    )]);
    fake.0
        .borrow_mut()
        .records
        .insert("alpha".into(), record(&[("DXVK_ASYNC", "0")]));
    let (tabs, _card) = open(&fake, cx);
    fake.0.borrow_mut().hold = true;
    tabs.update(cx, |t, cx| {
        t.protondb_apply(group("g", &[("DXVK_ASYNC", "1")]), "g".into(), cx);
        t.protondb_resolve("DXVK_ASYNC", OverwriteResolution::UseSuggestion, cx);
        t.protondb_confirm(cx);
    });
    flush(&tabs, cx);
    // alpha's write (without the variable) is held; the user moves to beta.
    tabs.update(cx, |t, cx| {
        t.sync_profile(with_app("beta", LaunchMethod::ProtonRun, "620"), cx);
    });
    cx.run_until_parked();
    fake.0.borrow_mut().hold = false;
    fake.0.borrow_mut().accept_error = Some("profile changed on disk".into());
    release(&fake, cx);
    let backend = fake.0.borrow();
    assert_eq!(
        backend.saves,
        [("alpha".to_owned(), record(&[]))],
        "the apply removed the variable from alpha"
    );
    assert_eq!(
        backend.accepts,
        [(
            "alpha".to_owned(),
            Acceptance::EnvVar {
                key: "DXVK_ASYNC".into(),
                value: "0".into(),
            }
        )],
        "the restore writes it back to alpha, not the shown beta"
    );
    assert_eq!(
        backend.records.get("alpha"),
        Some(&record(&[("DXVK_ASYNC", "0")]))
    );
}
