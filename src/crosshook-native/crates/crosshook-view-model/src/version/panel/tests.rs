//! Version panel reducer and selector tests.

use super::*;
use crate::testing::Script;
use crate::version::model::VersionSnapshot;

fn snapshot(status: VersionStatus) -> VersionSnapshot {
    VersionSnapshot {
        steam_app_id: "12345".into(),
        steam_build_id: Some("100".into()),
        trainer_version: Some("v1.0".into()),
        trainer_file_hash: Some("abc123".into()),
        human_game_ver: None,
        status,
        checked_at: "2026-12-01T10:00:00Z".into(),
    }
}

fn check(stored: VersionStatus, live: VersionStatus) -> VersionCheck {
    VersionCheck {
        current_build_id: Some("200".into()),
        snapshot: Some(snapshot(stored)),
        live_status: live,
    }
}

fn show(profile: &str) -> VersionIntent {
    VersionIntent::Show {
        profile: profile.into(),
        metadata_available: true,
    }
}

fn check_effect(name: &str, seq: u64) -> VersionEffect {
    VersionEffect::Check {
        name: name.into(),
        seq,
    }
}

fn failed(kind: ServiceErrorKind, message: &str) -> ServiceError {
    ServiceError::new(kind, message)
}

/// A panel showing `game` with a game-updated snapshot.
fn mismatched() -> Script<VersionPanel> {
    Script::new(VersionPanel::default())
        .step(show("game"), [check_effect("game", 1)])
        .step(
            VersionIntent::Checked {
                seq: 1,
                result: Ok(check(
                    VersionStatus::GameUpdated,
                    VersionStatus::GameUpdated,
                )),
            },
            [],
        )
}

#[test]
fn a_mismatch_badge_is_cleared_by_acknowledging() {
    let mut panel = mismatched()
        .assert_state(|p| {
            assert_eq!(p.badge(), Some(VersionBadge::Mismatch));
            assert_eq!(p.status(), Some(VersionStatus::GameUpdated));
            assert!(p.shows_acknowledge());
        })
        .step(
            VersionIntent::Acknowledge,
            [VersionEffect::Acknowledge {
                name: "game".into(),
                generation: 1,
            }],
        )
        .assert_state(|p| assert!(p.acknowledging()))
        // A second press while the first runs does nothing.
        .step(VersionIntent::Acknowledge, [])
        .step(
            VersionIntent::Acknowledged {
                generation: 1,
                result: Ok(()),
            },
            [check_effect("game", 2)],
        )
        .assert_state(|p| {
            assert_eq!(p.badge(), Some(VersionBadge::Match), "cleared at once");
            assert!(!p.shows_acknowledge());
            assert_eq!(p.notice(), Some(VERIFIED));
            assert!(p.refreshing());
        })
        .step(
            VersionIntent::Checked {
                seq: 2,
                result: Ok(check(VersionStatus::Matched, VersionStatus::Matched)),
            },
            [],
        )
        .assert_state(|p| {
            assert_eq!(p.badge(), Some(VersionBadge::Match));
            assert!(!p.refreshing());
        })
        .into_inner();
    // Other screens learn of the write once.
    assert_eq!(panel.take_written().as_deref(), Some("game"));
    assert_eq!(panel.take_written(), None);
}

#[test]
fn a_check_started_before_the_acknowledge_cannot_bring_the_badge_back() {
    let _ = mismatched()
        .step(VersionIntent::Refresh, [check_effect("game", 2)])
        .step(
            VersionIntent::Acknowledge,
            [VersionEffect::Acknowledge {
                name: "game".into(),
                generation: 1,
            }],
        )
        .step(
            VersionIntent::Acknowledged {
                generation: 1,
                result: Ok(()),
            },
            [check_effect("game", 3)],
        )
        // The check asked before the acknowledge answers with the old status.
        .step(
            VersionIntent::Checked {
                seq: 2,
                result: Ok(check(
                    VersionStatus::GameUpdated,
                    VersionStatus::GameUpdated,
                )),
            },
            [],
        )
        .assert_state(|p| assert_eq!(p.badge(), Some(VersionBadge::Match)));
}

#[test]
fn a_failed_acknowledge_keeps_the_badge_and_shows_a_fixed_sentence() {
    let mut panel = mismatched()
        .step(
            VersionIntent::Acknowledge,
            [VersionEffect::Acknowledge {
                name: "game".into(),
                generation: 1,
            }],
        )
        .step(
            VersionIntent::Acknowledged {
                generation: 1,
                result: Err(failed(
                    ServiceErrorKind::Internal,
                    "SQL: disk I/O at /home/x",
                )),
            },
            [],
        )
        .assert_state(|p| {
            assert_eq!(p.badge(), Some(VersionBadge::Mismatch));
            assert_eq!(p.acknowledge_error(), Some(ACKNOWLEDGE_FAILED));
            assert!(!p.acknowledging());
        })
        .into_inner();
    assert_eq!(panel.take_alert(), Some(ACKNOWLEDGE_FAILED));
    assert_eq!(panel.take_alert(), None, "raised once");
}

#[test]
fn acknowledge_is_only_offered_for_a_mismatch() {
    let _ = Script::new(VersionPanel::default())
        .step(show("game"), [check_effect("game", 1)])
        .step(
            VersionIntent::Checked {
                seq: 1,
                result: Ok(VersionCheck {
                    current_build_id: None,
                    snapshot: None,
                    live_status: VersionStatus::Untracked,
                }),
            },
            [],
        )
        .assert_state(|p| assert_eq!(p.badge(), Some(VersionBadge::Unknown)))
        .step(VersionIntent::Acknowledge, []);
}

#[test]
fn manual_version_set_validates_before_calling_the_service() {
    let long = "x".repeat(crate::version::MAX_TRAINER_VERSION_CHARS + 1);
    let _ = mismatched()
        .assert_state(|p| assert!(!p.can_submit(), "empty field"))
        .step(VersionIntent::Submit, [])
        .step(VersionIntent::InputChanged(long), [])
        .assert_state(|p| assert!(p.can_submit()))
        .step(VersionIntent::Submit, [])
        .assert_state(|p| {
            assert_eq!(p.input_error(), Some("Use 64 characters or fewer."));
        })
        .step(VersionIntent::InputChanged("v1\nv2".into()), [])
        .assert_state(|p| assert_eq!(p.input_error(), None, "editing clears the error"))
        .step(VersionIntent::Submit, [])
        .assert_state(|p| {
            assert_eq!(
                p.input_error(),
                Some("Remove line breaks and other control characters.")
            );
        })
        .step(VersionIntent::InputChanged("  v2.0.1 ".into()), [])
        .step(
            VersionIntent::Submit,
            [VersionEffect::SetVersion {
                name: "game".into(),
                version: "v2.0.1".into(),
                generation: 1,
            }],
        )
        .assert_state(|p| {
            assert!(p.setting());
            assert!(!p.can_submit(), "no second submit while saving");
        })
        .step(
            VersionIntent::VersionSet {
                generation: 1,
                result: Ok(()),
            },
            [check_effect("game", 2)],
        )
        .assert_state(|p| {
            assert_eq!(p.input(), "");
            assert_eq!(p.notice(), Some(VERSION_SAVED));
        });
}

#[test]
fn a_service_validation_error_is_shown_under_the_field() {
    let _ = mismatched()
        .step(VersionIntent::InputChanged("v3".into()), [])
        .step(
            VersionIntent::Submit,
            [VersionEffect::SetVersion {
                name: "game".into(),
                version: "v3".into(),
                generation: 1,
            }],
        )
        .step(
            VersionIntent::VersionSet {
                generation: 1,
                result: Err(failed(
                    ServiceErrorKind::NotFound,
                    "profile 'game' is not registered in the metadata store",
                )),
            },
            [],
        )
        .assert_state(|p| {
            assert_eq!(p.input_error(), Some(SET_FAILED), "no service text");
            assert_eq!(p.input(), "v3", "the text is kept for a retry");
        });
}

#[test]
fn without_metadata_the_badge_hides_and_nothing_is_called() {
    let _ = Script::new(VersionPanel::default())
        .step(
            VersionIntent::Show {
                profile: "game".into(),
                metadata_available: false,
            },
            [],
        )
        .assert_state(|p| {
            assert_eq!(p.badge(), None);
            assert_eq!(p.disabled_reason(), Some(METADATA_UNAVAILABLE));
        })
        .step(VersionIntent::InputChanged("v1".into()), [])
        .assert_state(|p| assert!(!p.can_submit()))
        .step(VersionIntent::Submit, [])
        .step(VersionIntent::Refresh, [])
        .step(VersionIntent::Acknowledge, []);
}

#[test]
fn an_unavailable_answer_disables_the_panel() {
    let _ = mismatched()
        .step(
            VersionIntent::Acknowledge,
            [VersionEffect::Acknowledge {
                name: "game".into(),
                generation: 1,
            }],
        )
        .step(
            VersionIntent::Acknowledged {
                generation: 1,
                result: Err(failed(
                    ServiceErrorKind::Unavailable,
                    "metadata database is unavailable",
                )),
            },
            [],
        )
        .assert_state(|p| {
            assert_eq!(p.badge(), None);
            assert_eq!(p.disabled_reason(), Some(METADATA_UNAVAILABLE));
            assert_eq!(p.acknowledge_error(), None);
        });
}

#[test]
fn answers_for_a_profile_the_user_left_are_dropped() {
    let _ = mismatched()
        .step(VersionIntent::InputChanged("v9".into()), [])
        .step(
            VersionIntent::Submit,
            [VersionEffect::SetVersion {
                name: "game".into(),
                version: "v9".into(),
                generation: 1,
            }],
        )
        .step(show("other"), [check_effect("other", 2)])
        .step(
            VersionIntent::VersionSet {
                generation: 1,
                result: Err(failed(ServiceErrorKind::Internal, "late")),
            },
            [],
        )
        .assert_state(|p| {
            assert_eq!(p.profile(), Some("other"));
            assert_eq!(p.input_error(), None);
            assert!(p.loading());
        })
        // Showing the same profile again does not re-check.
        .step(show("other"), []);
}

#[test]
fn a_failed_first_check_is_shown_and_a_failed_refresh_keeps_the_result() {
    let _ = Script::new(VersionPanel::default())
        .step(show("game"), [check_effect("game", 1)])
        .step(
            VersionIntent::Checked {
                seq: 1,
                result: Err(failed(
                    ServiceErrorKind::NotFound,
                    "profile file not found: /home/u/.config/crosshook/profiles/game.toml",
                )),
            },
            [],
        )
        .assert_state(|p| assert_eq!(p.check_error(), Some(CHECK_FAILED), "no path"))
        .step(VersionIntent::Refresh, [check_effect("game", 2)])
        .step(
            VersionIntent::Checked {
                seq: 2,
                result: Ok(check(VersionStatus::Matched, VersionStatus::Matched)),
            },
            [],
        )
        .step(VersionIntent::Refresh, [check_effect("game", 3)])
        .step(
            VersionIntent::Checked {
                seq: 3,
                result: Err(failed(ServiceErrorKind::Io, "read failed")),
            },
            [],
        )
        .assert_state(|p| {
            assert_eq!(p.badge(), Some(VersionBadge::Match));
            assert_eq!(p.check_error(), None);
        });
}

#[test]
fn the_badge_follows_the_stored_status_and_notes_an_unrecorded_change() {
    let acknowledged = check(VersionStatus::Matched, VersionStatus::GameUpdated);
    assert_eq!(acknowledged.status(), VersionStatus::Matched);
    assert_eq!(
        acknowledged.unrecorded_change(),
        Some(VersionStatus::GameUpdated)
    );

    let updating = check(VersionStatus::GameUpdated, VersionStatus::UpdateInProgress);
    assert_eq!(updating.status(), VersionStatus::UpdateInProgress);
    assert_eq!(updating.unrecorded_change(), None);

    let untracked = VersionCheck {
        current_build_id: None,
        snapshot: None,
        live_status: VersionStatus::Untracked,
    };
    assert_eq!(untracked.status().badge(), VersionBadge::Unknown);
    assert_eq!(untracked.unrecorded_change(), None);
}

#[test]
fn details_text_lists_the_snapshot() {
    let text = check(VersionStatus::GameUpdated, VersionStatus::GameUpdated).details_text("game");
    assert_eq!(
        text,
        "Profile: game\n\
         Version status: Game Updated\n\
         Current game build ID: 200\n\
         Steam app ID: 12345\n\
         Recorded game build ID: 100\n\
         Trainer version: v1.0\n\
         Trainer SHA-256: abc123\n\
         Recorded: 2026-12-01T10:00:00Z"
    );
    let empty = VersionCheck {
        current_build_id: None,
        snapshot: None,
        live_status: VersionStatus::Untracked,
    };
    assert_eq!(
        empty.details_text("game"),
        "Profile: game\nVersion status: Untracked\nCurrent game build ID: —\nNo version snapshot recorded yet."
    );
}

#[test]
fn statuses_parse_label_and_badge_like_classic() {
    for (wire, label, badge) in [
        ("matched", "Matched", VersionBadge::Match),
        ("game_updated", "Game Updated", VersionBadge::Mismatch),
        ("trainer_changed", "Trainer Changed", VersionBadge::Mismatch),
        ("both_changed", "Both Changed", VersionBadge::Mismatch),
        ("update_in_progress", "Updating", VersionBadge::Unknown),
        ("untracked", "Untracked", VersionBadge::Unknown),
        ("unknown", "Unknown", VersionBadge::Unknown),
    ] {
        let status = VersionStatus::parse(wire).expect(wire);
        assert_eq!(status.label(), label);
        assert_eq!(status.badge(), badge);
        assert_eq!(
            crate::health::table::version_label(Some(wire)),
            label,
            "the dashboard column uses the same labels"
        );
    }
    assert_eq!(VersionStatus::parse("bogus"), None);
}

#[test]
fn an_echoed_unchanged_value_keeps_the_error() {
    // Text inputs report their value again on Enter; that is not an edit.
    let _ = mismatched()
        .step(VersionIntent::InputChanged("v1\u{7}".into()), [])
        .step(VersionIntent::Submit, [])
        .step(VersionIntent::InputChanged("v1\u{7}".into()), [])
        .assert_state(|p| {
            assert_eq!(
                p.input_error(),
                Some("Remove line breaks and other control characters.")
            );
        });
}
