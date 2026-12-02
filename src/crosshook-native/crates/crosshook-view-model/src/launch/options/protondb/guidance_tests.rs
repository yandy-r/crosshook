//! The card's reducer: lookups and suggestions by generation, the profile
//! session, accept, apply with its confirmation, the status line and Copy.

use super::tests::{group, record};
use super::*;
use crate::launch::options::CopyLabel;
use crate::testing::Script;
use crate::{ServiceError, ServiceErrorKind};

fn lookup(generation: u64, app_id: &str, force: bool) -> ProtonDbEffect {
    ProtonDbEffect::Lookup {
        generation,
        app_id: app_id.into(),
        force,
    }
}

fn load(generation: u64, app_id: &str) -> ProtonDbEffect {
    load_for(generation, app_id, "A")
}

fn load_for(generation: u64, app_id: &str, profile: &str) -> ProtonDbEffect {
    ProtonDbEffect::LoadSuggestions {
        generation,
        app_id: app_id.into(),
        profile: profile.into(),
    }
}

fn show(profile: &str, app_id: &str) -> ProtonDbIntent {
    ProtonDbIntent::Show {
        profile: Some(profile.into()),
        app_id: app_id.into(),
    }
}

fn applied(message: &str) -> ProtonDbIntent {
    ProtonDbIntent::Applied {
        session: 1,
        message: message.into(),
    }
}

/// A card showing app 620: its lookup landed and the suggestions it held
/// back are requested (generation 3).
fn showing_620() -> Script<ProtonDbGuidance> {
    Script::new(ProtonDbGuidance::default())
        .step(show("A", " 620 "), [lookup(2, "620", false)])
        .step(
            ProtonDbIntent::LookupFinished {
                generation: 2,
                result: Ok(LookupResult::default()),
            },
            [load(3, "620")],
        )
}

#[test]
fn an_app_id_change_resets_and_drops_old_results() {
    Script::new(ProtonDbGuidance::default())
        .step(ProtonDbIntent::Refresh, [])
        .step(ProtonDbIntent::ReloadSuggestions, [])
        // The suggestions wait for the lookup, so they read what it cached.
        .step(show("A", " 620 "), [lookup(2, "620", false)])
        .step(show("A", "620"), [])
        .assert_state(|s| {
            assert!(s.is_loading());
            assert_eq!(s.lookup().state, LookupState::Loading);
        })
        .step(show("A", "730"), [lookup(4, "730", false)])
        .step(
            ProtonDbIntent::LookupFinished {
                generation: 2,
                result: Ok(LookupResult::default()),
            },
            [],
        )
        .assert_state(|s| assert!(s.is_loading(), "the old id's result is dropped"))
        .step(
            ProtonDbIntent::LookupFinished {
                generation: 4,
                result: Ok(LookupResult::default()),
            },
            [load(6, "730")],
        )
        // A Refresh outdates the request that started before it and
        // reloads the suggestions once it lands.
        .step(ProtonDbIntent::Refresh, [lookup(5, "730", true)])
        .step(
            ProtonDbIntent::SuggestionsFinished {
                generation: 6,
                result: Ok(SuggestionSet::default()),
            },
            [],
        )
        .assert_state(|s| assert!(s.suggestions().is_none()))
        .step(
            ProtonDbIntent::LookupFinished {
                generation: 5,
                result: Err(ServiceError::new(ServiceErrorKind::Internal, "offline")),
            },
            [load(8, "730")],
        )
        .assert_state(|s| {
            assert_eq!(s.lookup().state, LookupState::Unavailable);
            assert!(!s.is_loading());
        })
        .step(show("A", ""), [])
        .assert_state(|s| assert_eq!(s.lookup(), &LookupResult::default()))
        .into_inner();
}

#[test]
fn no_profile_drops_the_suggestions_in_flight() {
    showing_620()
        .step(
            ProtonDbIntent::Show {
                profile: None,
                app_id: "620".into(),
            },
            [],
        )
        .step(
            ProtonDbIntent::SuggestionsFinished {
                generation: 3,
                result: Ok(SuggestionSet::default()),
            },
            [],
        )
        .assert_state(|s| assert!(s.suggestions().is_none()))
        .into_inner();
}

#[test]
fn suggestions_land_by_generation_and_dismiss_removes_at_once() {
    let set = SuggestionSet {
        env_vars: vec![EnvVarSuggestion {
            key: "A".into(),
            value: "1".into(),
            status: SuggestionStatus::New,
            supporting_report_count: 1,
        }],
        catalog: vec![CatalogSuggestion {
            entry_id: "opt".into(),
            label: "Opt".into(),
            description: "Does".into(),
            status: SuggestionStatus::Dismissed,
            supporting_report_count: 1,
        }],
        is_stale: false,
    };
    showing_620()
        .step(ProtonDbIntent::ReloadSuggestions, [load(4, "620")])
        .step(
            ProtonDbIntent::SuggestionsFinished {
                generation: 3,
                result: Ok(SuggestionSet::default()),
            },
            [],
        )
        .assert_state(|s| assert!(s.suggestions().is_none()))
        .step(
            ProtonDbIntent::SuggestionsFinished {
                generation: 4,
                result: Ok(set),
            },
            [],
        )
        .assert_state(|s| {
            let shown = s.suggestions().expect("set");
            assert_eq!(shown.visible_env_vars().len(), 1);
            assert!(shown.visible_catalog().is_empty(), "dismissed stays hidden");
        })
        .step(ProtonDbIntent::Dismiss { key: "A".into() }, [])
        .assert_state(|s| assert!(s.suggestions().expect("set").env_vars.is_empty()))
        .into_inner();
}

#[test]
fn accept_runs_one_at_a_time_and_a_new_set_clears_its_error() {
    showing_620()
        .step(
            ProtonDbIntent::BeginAccept,
            [ProtonDbEffect::Accept { session: 1 }],
        )
        .step(ProtonDbIntent::BeginAccept, [])
        .step(
            ProtonDbIntent::AcceptFinished {
                session: 1,
                result: Err("Launch settings are still saving.".into()),
            },
            [],
        )
        .assert_state(|s| {
            assert!(!s.accept_pending());
            assert_eq!(s.accept_error(), Some("Launch settings are still saving."));
        })
        .step(ProtonDbIntent::ReloadSuggestions, [load(4, "620")])
        .step(
            ProtonDbIntent::SuggestionsFinished {
                generation: 4,
                result: Ok(SuggestionSet::default()),
            },
            [],
        )
        .assert_state(|s| assert_eq!(s.accept_error(), None))
        .into_inner();
}

#[test]
fn apply_opens_the_confirmation_on_conflicts_with_keep_current_defaults() {
    let current = record(&[("A", "old"), ("B", "old")]);
    let conflicted = group("g", &[("A", "new"), ("B", "new"), ("C", "1")]);
    let clean = group("h", &[("C", "1")]);
    let apply = |group: &RecommendationGroup, key: &str| ProtonDbIntent::RequestApply {
        group: group.clone(),
        group_key: key.into(),
        current: current.clone(),
    };
    let resolve = |key: &str| ProtonDbIntent::SetResolution {
        key: key.into(),
        resolution: OverwriteResolution::UseSuggestion,
    };
    showing_620()
        .step(apply(&conflicted, "g"), [])
        .assert_state(|s| {
            let pending = s.pending_overwrite().expect("confirmation");
            assert_eq!(pending.conflicts.len(), 2);
            assert!(pending.overwrite_keys().is_empty());
        })
        .step(resolve("B"), [])
        .step(resolve("ZZZ"), [])
        .step(
            ProtonDbIntent::ConfirmOverwrite,
            [ProtonDbEffect::Apply {
                group: conflicted.clone(),
                overwrite: vec!["B".into()],
                session: 1,
            }],
        )
        .assert_state(|s| {
            assert!(s.pending_overwrite().is_none());
            assert_eq!(
                s.applying_group(),
                Some("g"),
                "a confirmed overwrite is busy too"
            );
        })
        // One apply at a time: another group waits for this one.
        .step(apply(&clean, "h"), [])
        .step(applied("g done"), [ProtonDbEffect::HoldStatus { token: 2 }])
        // Without conflicts it applies at once and marks the group busy.
        .step(
            apply(&clean, "h"),
            [ProtonDbEffect::Apply {
                group: clean.clone(),
                overwrite: Vec::new(),
                session: 1,
            }],
        )
        .assert_state(|s| assert_eq!(s.applying_group(), Some("h")))
        .step(
            applied("Applied 1 env var."),
            [ProtonDbEffect::HoldStatus { token: 3 }],
        )
        .assert_state(|s| {
            assert_eq!(s.applying_group(), None);
            assert_eq!(s.status(), Some("Applied 1 env var."));
        })
        .step(apply(&group("e", &[]), "e"), [])
        .step(applied("later"), [ProtonDbEffect::HoldStatus { token: 4 }])
        .step(ProtonDbIntent::ClearStatus { token: 3 }, [])
        .assert_state(|s| assert_eq!(s.status(), Some("later")))
        .step(ProtonDbIntent::ClearStatus { token: 4 }, [])
        .assert_state(|s| assert_eq!(s.status(), None))
        .into_inner();
}

#[test]
fn cancel_closes_the_confirmation_without_applying() {
    showing_620()
        .step(
            ProtonDbIntent::RequestApply {
                group: group("g", &[("A", "new")]),
                group_key: "g".into(),
                current: record(&[("A", "old")]),
            },
            [],
        )
        // Another group waits while the confirmation is open.
        .step(
            ProtonDbIntent::RequestApply {
                group: group("h", &[("C", "1")]),
                group_key: "h".into(),
                current: record(&[("A", "old")]),
            },
            [],
        )
        .assert_state(|s| {
            assert_eq!(s.applying_group(), None);
            assert!(s.pending_overwrite().is_some(), "the confirmation stays");
        })
        .step(ProtonDbIntent::CancelOverwrite, [])
        .assert_state(|s| assert!(s.pending_overwrite().is_none()))
        .step(ProtonDbIntent::ConfirmOverwrite, [])
        .into_inner();
}

#[test]
fn copy_labels_hold_per_item_until_their_own_reset() {
    let copied = |key: &str, ok| ProtonDbIntent::Copied {
        key: key.into(),
        ok,
    };
    let hold = |key: &str, token| ProtonDbEffect::HoldCopyLabel {
        key: key.into(),
        token,
    };
    let reset = |key: &str, token| ProtonDbIntent::ResetCopyLabel {
        key: key.into(),
        token,
    };
    Script::new(ProtonDbGuidance::default())
        .step(copied("g:A", true), [hold("g:A", 1)])
        .step(copied("g:B", false), [hold("g:B", 2)])
        .assert_state(|s| {
            assert_eq!(s.copy_label("g:A"), Some(CopyLabel::Copied));
            assert_eq!(s.copy_label("g:B"), Some(CopyLabel::Failed));
        })
        .step(copied("g:A", true), [hold("g:A", 3)])
        .step(reset("g:A", 1), [])
        .assert_state(|s| assert_eq!(s.copy_label("g:A"), Some(CopyLabel::Copied)))
        .step(reset("g:A", 3), [])
        .step(reset("g:B", 2), [])
        .assert_state(|s| {
            assert_eq!(s.copy_label("g:A"), None);
            assert_eq!(s.copy_label("g:B"), None);
        })
        .into_inner();
}

#[test]
fn another_profile_of_the_same_app_drops_what_the_old_one_showed() {
    let current = record(&[("A", "old")]);
    showing_620()
        .step(
            ProtonDbIntent::SuggestionsFinished {
                generation: 3,
                result: Ok(SuggestionSet::default()),
            },
            [],
        )
        .step(
            ProtonDbIntent::BeginAccept,
            [ProtonDbEffect::Accept { session: 1 }],
        )
        .step(
            ProtonDbIntent::RequestApply {
                group: group("g", &[("A", "new")]),
                group_key: "g".into(),
                current,
            },
            [],
        )
        .step(
            applied("A's line"),
            [ProtonDbEffect::HoldStatus { token: 2 }],
        )
        .step(show("B", "620"), [load_for(4, "620", "B")])
        .assert_state(|s| {
            assert_eq!(s.profile(), Some("B"));
            assert_eq!(s.session(), 2);
            assert!(s.suggestions().is_none());
            assert!(s.pending_overwrite().is_none());
            assert!(!s.accept_pending());
            assert_eq!(s.status(), None);
            assert_eq!(s.lookup(), &LookupResult::default(), "the lookup stays");
        })
        // What A started lands on nothing.
        .step(
            ProtonDbIntent::SuggestionsFinished {
                generation: 3,
                result: Ok(SuggestionSet::default()),
            },
            [],
        )
        .assert_state(|s| assert!(s.suggestions().is_none(), "A's suggestions are dropped"))
        .step(
            ProtonDbIntent::AcceptFinished {
                session: 1,
                result: Err("A failed".into()),
            },
            [],
        )
        .step(applied("A again"), [])
        .assert_state(|s| {
            assert_eq!(s.accept_error(), None);
            assert_eq!(s.status(), None);
        })
        .step(show("B", "620"), [])
        .into_inner();
}

#[test]
fn a_reload_asked_for_during_a_refresh_waits_for_it() {
    showing_620()
        .step(ProtonDbIntent::Refresh, [lookup(3, "620", true)])
        .step(ProtonDbIntent::ReloadSuggestions, [])
        .step(
            ProtonDbIntent::LookupFinished {
                generation: 3,
                result: Ok(LookupResult::default()),
            },
            [load(6, "620")],
        )
        .into_inner();
}
