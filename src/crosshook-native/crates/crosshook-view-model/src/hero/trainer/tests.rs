use super::*;
use crate::library::SessionKind;

fn row(profile: &str, session: &str, kind: SessionKind, message: &str) -> InjectionRow {
    InjectionRow {
        id: 999,
        timestamp: "2026-06-05T12:00:00.000Z".into(),
        profile_name: profile.into(),
        session_id: session.into(),
        session_kind: kind,
        level: InjectionLevel::Info,
        source: InjectionSource::Trainer,
        message: message.into(),
        hook_name: None,
        unsupported_runtime: false,
    }
}

fn scope(profile: &str) -> TailScope {
    TailScope {
        profile_name: profile.into(),
        session_id: None,
        session_kind: Some(SessionKind::Trainer),
    }
}

#[test]
fn tail_scopes_to_profile_and_trainer_kind() {
    let mut tail = TrainerTail::new();
    let scope = scope("Synthetic Quest");
    assert!(tail.push(
        &scope,
        row("Synthetic Quest", "s1", SessionKind::Trainer, "kept")
    ));
    assert!(!tail.push(
        &scope,
        row("Other Quest", "s1", SessionKind::Trainer, "wrong profile")
    ));
    assert!(!tail.push(
        &scope,
        row("Synthetic Quest", "s1", SessionKind::Game, "game kind")
    ));
    assert_eq!(tail.len(), 1);
    assert_eq!(tail.rows()[0].message, "kept");
}

#[test]
fn retain_profile_keeps_only_that_profiles_rows_in_order() {
    let mut tail = TrainerTail::new();
    let any = scope("");
    assert!(tail.push(&any, row("Alpha", "a", SessionKind::Trainer, "a1")));
    assert!(tail.push(&any, row(" Beta ", "b", SessionKind::Trainer, "b1")));
    assert!(tail.push(&any, row("Beta", "b", SessionKind::Trainer, "b2")));
    tail.retain_profile("Beta ");
    let kept: Vec<&str> = tail.rows().iter().map(|r| r.message.as_str()).collect();
    assert_eq!(kept, ["b1", "b2"]);
    tail.retain_profile("Gamma");
    assert!(tail.is_empty());
}

#[test]
fn tail_scopes_to_session_when_one_is_selected() {
    let mut tail = TrainerTail::new();
    let scope = TailScope {
        profile_name: "Synthetic Quest".into(),
        session_id: Some("trainer-1".into()),
        session_kind: Some(SessionKind::Trainer),
    };
    assert!(tail.push(
        &scope,
        row("Synthetic Quest", "trainer-1", SessionKind::Trainer, "own")
    ));
    assert!(!tail.push(
        &scope,
        row(
            "Synthetic Quest",
            "trainer-2",
            SessionKind::Trainer,
            "other"
        )
    ));
    assert!(!tail.push(
        &scope,
        row("Synthetic Quest", "game-1", SessionKind::Game, "game")
    ));
    assert_eq!(tail.len(), 1);
}

#[test]
fn tail_is_capped_at_two_hundred_rows() {
    let mut tail = TrainerTail::new();
    let scope = scope("Synthetic Quest");
    for index in 0..205 {
        tail.push(
            &scope,
            row(
                "Synthetic Quest",
                "s1",
                SessionKind::Trainer,
                &format!("row {index}"),
            ),
        );
    }
    assert_eq!(tail.len(), MAX_TAIL_ROWS);
    assert_eq!(tail.rows().front().unwrap().message, "row 5");
    assert_eq!(tail.rows().back().unwrap().message, "row 204");
}

#[test]
fn retained_tail_survives_without_a_session_scope() {
    // No session selected (the session ended): the last session's rows
    // stay for the same profile, and a later row for that profile joins.
    let mut tail = TrainerTail::new();
    let live = TailScope {
        profile_name: "Synthetic Quest".into(),
        session_id: Some("trainer-1".into()),
        session_kind: Some(SessionKind::Trainer),
    };
    tail.push(
        &live,
        row(
            "Synthetic Quest",
            "trainer-1",
            SessionKind::Trainer,
            "before exit",
        ),
    );
    let retained = scope("Synthetic Quest");
    tail.push(
        &retained,
        row(
            "Synthetic Quest",
            "trainer-2",
            SessionKind::Trainer,
            "next session",
        ),
    );
    assert_eq!(tail.len(), 2);
    tail.retain_profile("Other Quest");
    assert!(tail.is_empty());
}

#[test]
fn line_text_and_time_match_classic() {
    let mut kept = row(
        "Synthetic Quest",
        "s1",
        SessionKind::Trainer,
        "Trainer event recorded.",
    );
    kept.hook_name = Some("HUD bridge".into());
    kept.level = InjectionLevel::Warning;
    kept.source = InjectionSource::Injection;
    assert_eq!(
        kept.line_text(),
        "12:00:00 Warning injection HUD bridge Trainer event recorded."
    );
    kept.unsupported_runtime = true;
    assert!(kept.line_text().ends_with("no DLL injection engine ran."));
    assert_eq!(format_time("2026-06-05T09:05:03.000Z"), "09:05:03");
    assert_eq!(format_time("not-a-time"), "not-a-time");
}

#[test]
fn legacy_mirrors_follow_loaded_hooks() {
    let config = InjectionConfig {
        loaded_hooks: vec![
            LoadedDllHook {
                id: "a".into(),
                name: "A".into(),
                path: "/a.dll".into(),
                enabled: true,
            },
            LoadedDllHook {
                id: "b".into(),
                name: "B".into(),
                path: "".into(),
                enabled: false,
            },
        ],
        ..InjectionConfig::default()
    };
    let (paths, flags) = config.legacy_mirrors();
    assert_eq!(paths, ["/a.dll", ""]);
    assert_eq!(flags, [true, false]);
}

#[test]
fn hook_validity_and_dll_hint_match_classic() {
    let valid = LoadedDllHook {
        id: "a".into(),
        name: "A".into(),
        path: "/a.dll".into(),
        enabled: true,
    };
    assert!(!valid.is_invalid());
    assert!(!valid.has_dll_hint());
    let blank_id = LoadedDllHook {
        id: "  ".into(),
        ..valid.clone()
    };
    assert!(blank_id.is_invalid());
    let nul = LoadedDllHook {
        name: "a\0b".into(),
        ..valid.clone()
    };
    assert!(nul.is_invalid());
    let hint = LoadedDllHook {
        path: "/hooks/readme.txt".into(),
        ..valid.clone()
    };
    assert!(hint.has_dll_hint());
    let empty = LoadedDllHook {
        path: "  ".into(),
        ..valid
    };
    assert!(!empty.has_dll_hint());
}

#[test]
fn timeout_clamp_and_option_values_match_classic() {
    assert_eq!(clamp_timeout("2500"), 2500);
    assert_eq!(clamp_timeout("-5"), 0);
    assert_eq!(clamp_timeout("abc"), 0);
    assert_eq!(InjectionMethod::LoadLibrary.label(), "LoadLibrary");
    assert_eq!(
        InjectionStage::GameProcessReady.as_str(),
        "game_process_ready"
    );
    assert_eq!(
        InjectionFallback::from_value("abort_launch"),
        Some(InjectionFallback::AbortLaunch)
    );
}

#[test]
fn the_dll_picker_offers_dll_files_and_remembers_them_as_dlls() {
    use crate::file_dialog::RecentList;
    use crate::profile::editor::PickerTarget;
    assert_eq!(DLL_PICKER.title, "Select DLL");
    let PickerTarget::File {
        filter: Some(filter),
    } = DLL_PICKER.target
    else {
        panic!("the DLL picker picks one filtered file");
    };
    assert_eq!(filter.extensions, ["dll"]);
    assert_eq!(DLL_PICKER.recent, Some(RecentList::Dll));
}
