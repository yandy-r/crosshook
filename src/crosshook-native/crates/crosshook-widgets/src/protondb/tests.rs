//! [`ProtonDbCard`] in a headless window: the tier and stale badges, a lookup-only card without
//! suggestion controls, and the callbacks of every control.

use std::cell::RefCell;
use std::rc::Rc;

use chrono::{DateTime, Utc};
use crosshook_view_model::launch::options::protondb::{
    CacheInfo, EnvSuggestion, EnvVarSuggestion, LookupResult, LookupState, ProtonDbEffect,
    ProtonDbGuidance, ProtonDbIntent, RecommendationGroup, Snapshot, SuggestionSet,
    SuggestionStatus,
};
use crosshook_view_model::ViewModel as _;
use gpui::{
    accesskit, div, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, VisualTestContext, Window,
};

use super::ProtonDbCard;
use crate::a11y::snapshot::{self, Recorder};
use crate::focus::{FocusId, FocusLayer};
use crate::form::tests::{drawn, keys, open};

const PREFIX: &str = "t.pdb";

pub(super) fn now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-12-02T12:00:00Z")
        .expect("now")
        .with_timezone(&Utc)
}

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

/// A lookup in `state` of gold data fetched on `fetched_at`, with `groups`.
pub(super) fn lookup(
    state: LookupState,
    fetched_at: &str,
    groups: Vec<RecommendationGroup>,
) -> LookupResult {
    LookupResult {
        state,
        cache: Some(CacheInfo {
            fetched_at: fetched_at.into(),
            from_cache: true,
        }),
        snapshot: Some(Snapshot {
            tier: "gold".into(),
            total_reports: Some(12),
            groups,
            source_url: "https://www.protondb.com/app/620".into(),
            ..Snapshot::default()
        }),
    }
}

/// The card state of profile `alpha` (Steam App ID 620) after `lookup` and `suggestions` landed.
pub(super) fn guidance(lookup: LookupResult, suggestions: SuggestionSet) -> ProtonDbGuidance {
    let mut state = ProtonDbGuidance::default();
    let effects = state.reduce(ProtonDbIntent::Show {
        profile: Some("alpha".into()),
        app_id: "620".into(),
    });
    let generation = effects
        .iter()
        .find_map(|effect| match effect {
            ProtonDbEffect::Lookup { generation, .. } => Some(*generation),
            _ => None,
        })
        .expect("the card looks the app id up");
    for effect in state.reduce(ProtonDbIntent::LookupFinished {
        generation,
        result: Ok(lookup),
    }) {
        if let ProtonDbEffect::LoadSuggestions { generation, .. } = effect {
            state.reduce(ProtonDbIntent::SuggestionsFinished {
                generation,
                result: Ok(suggestions.clone()),
            });
        }
    }
    state
}

pub(super) fn suggestions() -> SuggestionSet {
    SuggestionSet {
        env_vars: vec![
            EnvVarSuggestion {
                key: "WINEDEBUG".into(),
                value: "-all".into(),
                status: SuggestionStatus::Conflict,
                supporting_report_count: 3,
            },
            EnvVarSuggestion {
                key: "PROTON_LOG".into(),
                value: "1".into(),
                status: SuggestionStatus::New,
                supporting_report_count: 1,
            },
        ],
        ..SuggestionSet::default()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Every callback is set.
    Full,
    /// Only refresh, open and copy are set: no apply, accept or dismiss.
    LookupOnly,
}

/// One card, with every callback recording an event.
struct View {
    focus: FocusLayer,
    state: ProtonDbGuidance,
    mode: Mode,
    editable: bool,
    events: Rc<RefCell<Vec<String>>>,
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let log = |events: &Rc<RefCell<Vec<String>>>| {
            let events = events.clone();
            move |event: String| events.borrow_mut().push(event)
        };
        let (refresh, open_it, copy) = (log(&self.events), log(&self.events), log(&self.events));
        let mut card = ProtonDbCard::new(PREFIX, &self.state, now())
            .trainer_version(Some("1.2"))
            .editable(self.editable)
            .can_open(true)
            .on_refresh(move |_, _| refresh("refresh".into()))
            .on_open(move |_, _| open_it("open".into()))
            .on_copy(move |key, text, _, _| copy(format!("copy {key} {text}")));
        if self.mode == Mode::Full {
            let (apply, accept, dismiss) =
                (log(&self.events), log(&self.events), log(&self.events));
            card = card
                .on_apply(move |group, key, _, _| apply(format!("apply {} {key}", group.group_id)))
                .on_accept(move |acceptance, _, _| accept(format!("accept {acceptance:?}")))
                .on_dismiss(move |key, _, _| dismiss(format!("dismiss {key}")));
        }
        let card = card.build(&mut self.focus, window, cx);
        let root = div().size_full().children(card);
        self.focus.install(root, |v: &mut View| &mut v.focus, cx)
    }
}

fn open_view(
    state: ProtonDbGuidance,
    mode: Mode,
    editable: bool,
    cx: &mut TestAppContext,
) -> (
    Entity<View>,
    &mut VisualTestContext,
    Rc<RefCell<Vec<String>>>,
) {
    cx.update(|cx| cx.set_global(Recorder::default()));
    let events = Rc::new(RefCell::new(Vec::new()));
    let shared = events.clone();
    let (view, cx) = open(cx, move |_, cx| View {
        focus: FocusLayer::new("t", cx),
        state,
        mode,
        editable,
        events: shared,
    });
    (view, cx, events)
}

/// The `(key, name)` of the buttons in the last fresh frame's accessibility tree.
pub(super) fn buttons(cx: &mut VisualTestContext) -> Vec<(String, String)> {
    cx.update(|window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    cx.run_until_parked();
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    let tree = accesskit_consumer::Tree::new(update, true);
    let state = tree.state();
    keys.into_iter()
        .zip(state.root().children())
        .filter(|(_, node)| node.role() == accesskit::Role::Button)
        .map(|((key, _), node)| (key, node.label().unwrap_or_default()))
        .collect()
}

/// The keys of the buttons in the last fresh frame's accessibility tree.
fn button_keys(cx: &mut VisualTestContext) -> Vec<String> {
    buttons(cx).into_iter().map(|(key, _)| key).collect()
}

/// Focuses control `suffix` and presses Enter on it.
fn press(view: &Entity<View>, cx: &mut VisualTestContext, suffix: &str) {
    let id = FocusId::new(format!("{PREFIX}.{suffix}"));
    cx.update(|window, app| {
        view.update(app, |v, cx| v.focus.focus(&id, window, cx));
    });
    cx.run_until_parked();
    keys(cx, "enter");
}

fn full(
    cx: &mut TestAppContext,
    editable: bool,
) -> (
    Entity<View>,
    &mut VisualTestContext,
    Rc<RefCell<Vec<String>>>,
) {
    let state = guidance(
        lookup(
            LookupState::Ready,
            "2026-12-01T11:00:00Z",
            vec![group("g", &[("DXVK_ASYNC", "1")])],
        ),
        suggestions(),
    );
    open_view(state, Mode::Full, editable, cx)
}

#[gpui::test]
fn a_ready_lookup_shows_the_tier_badge_the_summary_and_no_stale_badge(cx: &mut TestAppContext) {
    let (_view, cx, _) = full(cx, true);
    assert!(drawn(cx, "section:ProtonDB Guidance"));
    assert!(drawn(cx, "pill:Gold"));
    assert!(drawn(cx, "Reports: 12"));
    assert!(drawn(cx, "Trainer version: 1.2"));
    assert!(drawn(cx, "Last updated: yesterday"));
    assert!(!drawn(cx, "pill:Stale · yesterday"));
    assert!(drawn(cx, "code:DXVK_ASYNC=1"));
    assert!(drawn(cx, "Reports • 2 supporting reports"));
}

#[gpui::test]
fn a_stale_lookup_shows_a_stale_badge_next_to_the_tier(cx: &mut TestAppContext) {
    let state = guidance(
        lookup(LookupState::Stale, "2026-11-28T12:00:00Z", Vec::new()),
        SuggestionSet::default(),
    );
    let (_view, cx, _) = open_view(state, Mode::Full, true, cx);
    assert!(drawn(cx, "pill:Gold"));
    assert!(drawn(cx, "pill:Stale · 4 days ago"));
    assert!(drawn(
        cx,
        "banner:Showing cached ProtonDB guidance because the live lookup failed."
    ));
}

#[gpui::test]
fn the_card_without_an_app_id_draws_nothing(cx: &mut TestAppContext) {
    let (_view, cx, _) = open_view(ProtonDbGuidance::default(), Mode::Full, true, cx);
    assert!(!drawn(cx, "section:ProtonDB Guidance"));
    assert!(button_keys(cx).is_empty());
}

#[gpui::test]
fn without_a_snapshot_the_header_names_the_lookup_state(cx: &mut TestAppContext) {
    let mut state = ProtonDbGuidance::default();
    state.reduce(ProtonDbIntent::Show {
        profile: Some("alpha".into()),
        app_id: "620".into(),
    });
    let (_view, cx, _) = open_view(state, Mode::Full, true, cx);
    assert!(drawn(cx, "pill:Loading ProtonDB"));
    assert!(!drawn(cx, "pill:Gold"));
}

#[gpui::test]
fn a_lookup_only_card_has_no_apply_enable_overwrite_or_dismiss_controls(cx: &mut TestAppContext) {
    let state = guidance(
        lookup(
            LookupState::Ready,
            "2026-12-01T11:00:00Z",
            vec![group("g", &[("DXVK_ASYNC", "1")])],
        ),
        suggestions(),
    );
    let (_view, cx, _) = open_view(state, Mode::LookupOnly, true, cx);
    assert!(drawn(cx, "pill:Gold"));
    assert!(drawn(cx, "code:DXVK_ASYNC=1"), "the data is still shown");
    assert!(!drawn(cx, "Smart Suggestions"), "no suggestion to act on");
    let buttons = button_keys(cx);
    for kept in ["open", "refresh", "group.0.env.0.copy"] {
        let id = format!("{PREFIX}.{kept}");
        assert!(buttons.contains(&id), "{id}: {buttons:?}");
    }
    for hidden in ["apply", "accept", "dismiss"] {
        assert!(
            buttons.iter().all(|key| !key.contains(hidden)),
            "{hidden}: {buttons:?}"
        );
    }
}

#[gpui::test]
fn every_control_reports_its_intent(cx: &mut TestAppContext) {
    let (view, cx, events) = full(cx, true);
    let buttons = button_keys(cx);
    for expected in [
        "group.0.apply",
        "smart.env.0.accept",
        "smart.env.0.dismiss",
        "smart.env.1.accept",
    ] {
        assert!(
            buttons.contains(&format!("{PREFIX}.{expected}")),
            "{expected}: {buttons:?}"
        );
    }
    for control in [
        "refresh",
        "open",
        "group.0.env.0.copy",
        "group.0.apply",
        "smart.env.0.accept",
        "smart.env.1.accept",
        "smart.env.0.dismiss",
    ] {
        press(&view, cx, control);
    }
    assert_eq!(
        events.borrow().as_slice(),
        [
            "refresh",
            "open",
            "copy g:DXVK_ASYNC DXVK_ASYNC=1",
            "apply g g",
            "accept EnvVar { key: \"WINEDEBUG\", value: \"-all\" }",
            "accept EnvVar { key: \"PROTON_LOG\", value: \"1\" }",
            "dismiss WINEDEBUG",
        ]
    );
}

#[gpui::test]
fn apply_enable_and_overwrite_are_inert_while_the_profile_cannot_be_edited(
    cx: &mut TestAppContext,
) {
    let (view, cx, events) = full(cx, false);
    for control in ["group.0.apply", "smart.env.0.accept", "smart.env.1.accept"] {
        press(&view, cx, control);
    }
    assert!(events.borrow().is_empty(), "{:?}", events.borrow());
    // Dismiss and Copy do not change the profile, so they still work.
    press(&view, cx, "smart.env.0.dismiss");
    press(&view, cx, "group.0.env.0.copy");
    assert_eq!(events.borrow().len(), 2);
}

#[gpui::test]
fn an_open_confirmation_and_a_running_accept_lock_the_apply_buttons(cx: &mut TestAppContext) {
    let mut state = guidance(
        lookup(
            LookupState::Ready,
            "2026-12-01T11:00:00Z",
            vec![group("g", &[("WINEDEBUG", "-all")])],
        ),
        suggestions(),
    );
    state.reduce(ProtonDbIntent::RequestApply {
        group: group("g", &[("WINEDEBUG", "-all")]),
        group_key: "g".into(),
        current: [("WINEDEBUG".to_owned(), "err".to_owned())]
            .into_iter()
            .collect(),
    });
    assert!(state.pending_overwrite().is_some());
    let (view, cx, events) = open_view(state, Mode::Full, true, cx);
    press(&view, cx, "group.0.apply");
    assert!(events.borrow().is_empty(), "apply waits for the dialog");
    // The confirmation is not drawn inline: it is the owner's modal.
    assert!(!drawn(
        cx,
        "Confirm conflicting environment-variable updates"
    ));

    let mut running = guidance(
        lookup(LookupState::Ready, "2026-12-01T11:00:00Z", Vec::new()),
        suggestions(),
    );
    running.reduce(ProtonDbIntent::BeginAccept);
    let (view, cx, events) = open_view(running, Mode::Full, true, cx);
    press(&view, cx, "smart.env.1.accept");
    assert!(events.borrow().is_empty(), "one accept at a time");
}

#[gpui::test]
fn untrusted_text_is_flattened_to_one_line(cx: &mut TestAppContext) {
    let mut hostile = group("g", &[("A", "x\u{202e}y\nz")]);
    hostile.title = "Fix\u{7}es\r\nhere".into();
    let state = guidance(
        lookup(LookupState::Ready, "2026-12-01T11:00:00Z", vec![hostile]),
        SuggestionSet::default(),
    );
    let (_view, cx, _) = open_view(state, Mode::Full, true, cx);
    assert!(drawn(cx, "Fix es here"), "control characters become spaces");
    assert!(!drawn(cx, "code:A=x\u{202e}y\nz"));
}
