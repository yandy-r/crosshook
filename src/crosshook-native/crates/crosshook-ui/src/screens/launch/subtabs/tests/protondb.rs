//! The Environment tab's ProtonDB card over the fake ports: when it shows,
//! the lookup and suggestions, "Apply Suggested Env Vars" with its overwrite
//! confirmation and catalog routing, the smart-suggestion accept, Dismiss and
//! Copy.

use crosshook_view_model::launch::options::protondb::{
    Acceptance, CatalogEnvIndex, EnvSuggestion, EnvVarSuggestion, LookupResult, LookupState,
    OverwriteResolution, RecommendationGroup, Snapshot, SuggestionSet, SuggestionStatus,
};
use crosshook_view_model::launch::options::CopyLabel;
use crosshook_view_model::launch::LaunchMethod;
use gpui::{Entity, TestAppContext};

use super::super::protondb_flow::STILL_SAVING;
use super::super::{LaunchProfile, LaunchSubTabs, ProtonDbCard};
use super::{edit_rows, env_record, record, release, tabs_with, Fake};
use crate::platform::clipboard::Clipboard as _;

pub(super) fn group(id: &str, vars: &[(&str, &str)]) -> RecommendationGroup {
    RecommendationGroup {
        group_id: id.into(),
        title: format!("Group {id}"),
        env_vars: vars
            .iter()
            .map(|(key, value)| EnvSuggestion {
                key: (*key).into(),
                value: (*value).into(),
                source_label: "Reports".into(),
                supporting_report_count: Some(2),
            })
            .collect(),
        ..RecommendationGroup::default()
    }
}

pub(super) fn ready(groups: Vec<RecommendationGroup>) -> LookupResult {
    LookupResult {
        state: LookupState::Ready,
        cache: None,
        snapshot: Some(Snapshot {
            tier: "gold".into(),
            groups,
            source_url: "https://www.protondb.com/app/620".into(),
            ..Snapshot::default()
        }),
    }
}

pub(super) fn with_app(name: &str, method: LaunchMethod, app_id: &str) -> Option<LaunchProfile> {
    Some(LaunchProfile {
        name: name.into(),
        method,
        trainer_host_path: String::new(),
        steam_app_id: app_id.into(),
        trainer_version: Some("1.0".into()),
    })
}

pub(super) fn open(
    fake: &Fake,
    cx: &mut TestAppContext,
) -> (Entity<LaunchSubTabs>, Entity<ProtonDbCard>) {
    let tabs = tabs_with(fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(with_app("alpha", LaunchMethod::ProtonRun, " 620 "), cx);
    });
    cx.run_until_parked();
    let card = tabs.read_with(cx, |t, _| t.protondb().cloned().expect("card"));
    (tabs, card)
}

pub(super) fn flush(tabs: &Entity<LaunchSubTabs>, cx: &mut TestAppContext) {
    tabs.update(cx, LaunchSubTabs::flush);
    cx.run_until_parked();
}

pub(super) fn status(card: &Entity<ProtonDbCard>, cx: &mut TestAppContext) -> Option<String> {
    card.read_with(cx, |card, _| card.state().status().map(str::to_owned))
}

#[gpui::test]
fn the_card_looks_up_the_app_id_of_a_proton_profile(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0.borrow_mut().lookup = Some(ready(Vec::new()));
    let (tabs, card) = open(&fake, cx);
    assert_eq!(fake.0.borrow().lookups, [("620".to_owned(), false)]);
    assert_eq!(
        fake.0.borrow().suggestion_requests,
        [("620".to_owned(), "alpha".to_owned())]
    );
    assert_eq!(
        card.read_with(cx, |card, _| card.state().lookup().state),
        LookupState::Ready
    );
    // The same profile again asks nothing; Refresh skips the fresh cache.
    tabs.update(cx, |t, cx| {
        t.sync_profile(with_app("alpha", LaunchMethod::ProtonRun, "620"), cx);
    });
    card.update(cx, ProtonDbCard::refresh);
    cx.run_until_parked();
    assert_eq!(
        fake.0.borrow().lookups,
        [("620".to_owned(), false), ("620".to_owned(), true)]
    );
    // Native profiles, and profiles without an app id, show no card.
    for profile in [
        with_app("alpha", LaunchMethod::Native, "620"),
        with_app("alpha", LaunchMethod::ProtonRun, ""),
    ] {
        tabs.update(cx, |t, cx| t.sync_profile(profile, cx));
        cx.run_until_parked();
        assert_eq!(
            card.read_with(cx, |card, _| card.state().app_id().to_owned()),
            ""
        );
    }
}

#[gpui::test]
fn a_failed_lookup_reads_unavailable(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let (_tabs, card) = open(&fake, cx);
    assert_eq!(
        card.read_with(cx, |card, _| card.state().lookup().state),
        LookupState::Unavailable
    );
}

#[gpui::test]
fn applying_a_group_without_conflicts_saves_its_variables(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let suggested = group("g", &[("DXVK_ASYNC", "1"), ("PROTON_LOG", "1")]);
    fake.0.borrow_mut().lookup = Some(ready(vec![suggested.clone()]));
    let (tabs, card) = open(&fake, cx);
    tabs.update(cx, |t, cx| t.protondb_apply(suggested, "g".into(), cx));
    flush(&tabs, cx);
    assert_eq!(
        fake.0.borrow().saves.last().cloned(),
        Some((
            "alpha".to_owned(),
            record(&[("DXVK_ASYNC", "1"), ("PROTON_LOG", "1")])
        ))
    );
    assert_eq!(status(&card, cx).as_deref(), Some("Applied 2 env vars."));
    // The line clears after four seconds.
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(4_000));
    cx.run_until_parked();
    assert_eq!(status(&card, cx), None);
}

#[gpui::test]
fn conflicts_ask_per_key_before_anything_is_applied(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0
        .borrow_mut()
        .records
        .insert("alpha".into(), record(&[("A", "old"), ("B", "old")]));
    let suggested = group("g", &[("A", "new"), ("B", "new")]);
    fake.0.borrow_mut().lookup = Some(ready(vec![suggested.clone()]));
    let (tabs, card) = open(&fake, cx);
    tabs.update(cx, |t, cx| t.protondb_apply(suggested, "g".into(), cx));
    cx.run_until_parked();
    assert!(card.read_with(cx, |card, _| card.state().pending_overwrite().is_some()));
    assert!(fake.0.borrow().saves.is_empty(), "nothing applied yet");
    tabs.update(cx, |t, cx| {
        t.protondb_resolve("B", OverwriteResolution::UseSuggestion, cx);
        t.protondb_confirm(cx);
    });
    flush(&tabs, cx);
    assert_eq!(
        fake.0.borrow().saves.last().cloned(),
        Some(("alpha".to_owned(), record(&[("A", "old"), ("B", "new")])))
    );
    assert_eq!(status(&card, cx).as_deref(), Some("Applied 1 env var."));
    assert_eq!(
        env_record(&tabs, cx),
        Some(record(&[("A", "old"), ("B", "new")]))
    );
}

#[gpui::test]
fn cancel_applies_nothing(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0
        .borrow_mut()
        .records
        .insert("alpha".into(), record(&[("A", "old")]));
    let suggested = group("g", &[("A", "new")]);
    let (tabs, card) = open(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.protondb_apply(suggested, "g".into(), cx);
        t.protondb_cancel(cx);
    });
    flush(&tabs, cx);
    assert!(card.read_with(cx, |card, _| card.state().pending_overwrite().is_none()));
    assert!(fake.0.borrow().saves.is_empty());
}

#[gpui::test]
fn a_catalog_pair_is_enabled_through_the_checked_accept_after_the_write(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0.borrow_mut().catalog_env = CatalogEnvIndex::new([(
        "use_dxvk_async".to_owned(),
        vec![("DXVK_ASYNC".to_owned(), "1".to_owned())],
    )]);
    let suggested = group("g", &[("DXVK_ASYNC", "1"), ("PROTON_LOG", "1")]);
    let (tabs, card) = open(&fake, cx);
    fake.0.borrow_mut().hold = true;
    tabs.update(cx, |t, cx| t.protondb_apply(suggested, "g".into(), cx));
    flush(&tabs, cx);
    assert!(
        !fake.0.borrow().held.is_empty(),
        "the Environment write is held"
    );
    assert!(
        fake.0.borrow().accepts.is_empty(),
        "the optimization waits for the write"
    );
    fake.0.borrow_mut().hold = false;
    release(&fake, cx);
    assert_eq!(
        fake.0.borrow().saves.last().cloned(),
        Some(("alpha".to_owned(), record(&[("PROTON_LOG", "1")])))
    );
    assert_eq!(
        fake.0.borrow().accepts,
        [(
            "alpha".to_owned(),
            Acceptance::Catalog {
                entry_id: "use_dxvk_async".into()
            }
        )]
    );
    assert_eq!(
        status(&card, cx).as_deref(),
        Some("Applied 1 optimization and 1 env var.")
    );
}

fn env_suggestion(key: &str, value: &str, status: SuggestionStatus) -> EnvVarSuggestion {
    EnvVarSuggestion {
        key: key.into(),
        value: value.into(),
        status,
        supporting_report_count: 3,
    }
}

#[gpui::test]
fn accepting_a_suggestion_waits_for_the_launch_settings_then_reloads(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0.borrow_mut().lookup = Some(ready(Vec::new()));
    fake.0.borrow_mut().suggestions = SuggestionSet {
        env_vars: vec![env_suggestion("WINEDEBUG", "-all", SuggestionStatus::New)],
        ..SuggestionSet::default()
    };
    let (tabs, card) = open(&fake, cx);
    // A typed edit is written before the accept rewrites the profile.
    edit_rows(
        &tabs,
        vec![crosshook_widgets::form::KeyValueRow::new("", "")],
        None,
        cx,
    );
    edit_rows(
        &tabs,
        vec![crosshook_widgets::form::KeyValueRow::new("MINE", "1")],
        None,
        cx,
    );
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
    let backend = fake.0.borrow();
    assert_eq!(
        backend.saves,
        [("alpha".to_owned(), record(&[("MINE", "1")]))]
    );
    assert_eq!(backend.accepts.len(), 1);
    assert_eq!(
        backend.suggestion_requests.len(),
        2,
        "the suggestions reload"
    );
    drop(backend);
    assert_eq!(
        env_record(&tabs, cx),
        Some(record(&[("MINE", "1"), ("WINEDEBUG", "-all")])),
        "the Environment tab shows the accepted variable"
    );
    assert!(!card.read_with(cx, |card, _| card.state().accept_pending()));
}

#[gpui::test]
fn a_failed_accept_or_write_shows_the_error(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0.borrow_mut().lookup = Some(ready(Vec::new()));
    let (tabs, card) = open(&fake, cx);
    fake.0.borrow_mut().accept_error = Some("env var suggestion failed safety validation".into());
    let accept = Acceptance::EnvVar {
        key: "LD_PRELOAD".into(),
        value: "x".into(),
    };
    tabs.update(cx, |t, cx| t.protondb_accept(accept.clone(), cx));
    cx.run_until_parked();
    assert_eq!(
        card.read_with(cx, |card, _| card.state().accept_error().map(str::to_owned)),
        Some("env var suggestion failed safety validation".to_owned())
    );
    // A failed Environment write keeps the accept from running.
    fake.0.borrow_mut().fail = true;
    edit_rows(
        &tabs,
        vec![crosshook_widgets::form::KeyValueRow::new("", "")],
        None,
        cx,
    );
    edit_rows(
        &tabs,
        vec![crosshook_widgets::form::KeyValueRow::new("A", "1")],
        Some(0),
        cx,
    );
    tabs.update(cx, |t, cx| t.protondb_accept(accept, cx));
    cx.run_until_parked();
    assert_eq!(
        card.read_with(cx, |card, _| card.state().accept_error().map(str::to_owned)),
        Some(STILL_SAVING.to_owned())
    );
    assert!(fake.0.borrow().accepts.is_empty());
}

#[gpui::test]
fn dismiss_and_copy(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0.borrow_mut().lookup = Some(ready(Vec::new()));
    fake.0.borrow_mut().suggestions = SuggestionSet {
        env_vars: vec![env_suggestion("A", "1", SuggestionStatus::Conflict)],
        ..SuggestionSet::default()
    };
    let (_tabs, card) = open(&fake, cx);
    card.update(cx, |card, cx| card.dismiss("A".into(), cx));
    cx.run_until_parked();
    assert!(card.read_with(cx, |card, _| card
        .state()
        .suggestions()
        .is_some_and(|set| set.env_vars.is_empty())));
    assert_eq!(
        fake.0.borrow().dismissals,
        [("alpha".to_owned(), "620".to_owned(), "A".to_owned())]
    );
    card.update(cx, |card, cx| card.copy("g:A".into(), "A=1".into(), cx));
    let clipboard = fake.0.borrow().clipboard.clone();
    assert_eq!(
        cx.update(|cx| clipboard.read_text(cx)).as_deref(),
        Some("A=1")
    );
    assert_eq!(
        card.read_with(cx, |card, _| card.state().copy_label("g:A")),
        Some(CopyLabel::Copied)
    );
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(2_000));
    cx.run_until_parked();
    assert_eq!(
        card.read_with(cx, |card, _| card.state().copy_label("g:A")),
        None
    );
}
