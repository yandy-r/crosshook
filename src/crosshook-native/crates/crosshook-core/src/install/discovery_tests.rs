use super::*;

#[test]
fn discovery_prefers_game_like_executables_over_setup_and_redist_binaries() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let drive_c = temp_dir.path().join("drive_c");
    let game_dir = drive_c.join("Games").join("Example Game");
    let redist_dir = drive_c.join("Program Files").join("Common Files");
    let setup_dir = drive_c.join("Downloads");

    fs::create_dir_all(&game_dir).expect("game dir");
    fs::create_dir_all(&redist_dir).expect("redist dir");
    fs::create_dir_all(&setup_dir).expect("setup dir");

    fs::write(game_dir.join("ExampleGame.exe"), b"game").expect("game exe");
    fs::write(game_dir.join("ExampleGameLauncher.exe"), b"launcher").expect("launcher exe");
    fs::write(redist_dir.join("vcredist_x64.exe"), b"redist").expect("redist exe");
    fs::write(setup_dir.join("setup.exe"), b"setup").expect("setup exe");

    let candidates = discover_game_executable_candidates(
        temp_dir.path(),
        "example-game",
        "Example Game",
        setup_dir.join("setup.exe").to_string_lossy().as_ref(),
    );

    assert_eq!(
        candidates
            .first()
            .map(|path| path.file_name().unwrap().to_string_lossy()),
        Some("ExampleGame.exe".into())
    );
    assert!(
        candidates
            .iter()
            .position(|path| path == &setup_dir.join("setup.exe"))
            .unwrap()
            > 0,
        "installer media should be de-ranked behind the main executable"
    );
}

#[test]
fn discovery_uses_bounded_recursive_scan_under_drive_c() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let drive_c = temp_dir.path().join("drive_c");
    let deep_dir = drive_c
        .join("level1")
        .join("level2")
        .join("level3")
        .join("level4")
        .join("level5")
        .join("level6");

    fs::create_dir_all(&deep_dir).expect("deep dir");
    fs::write(deep_dir.join("DeepGame.exe"), b"deep game").expect("deep game exe");

    let candidates =
        discover_game_executable_candidates(temp_dir.path(), "deep-game", "Deep Game", "");

    assert!(
        candidates
            .iter()
            .any(|path| path.file_name().and_then(|value| value.to_str()) == Some("DeepGame.exe")),
        "deep executables within the configured scan depth should still be discovered"
    );
}

#[test]
fn discovery_uses_pfx_child_when_prefix_path_is_compatdata_root() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let compatdata_root = temp_dir.path().join("compatdata-root");
    let drive_c = compatdata_root.join("pfx").join("drive_c");
    let game_dir = drive_c.join("Games").join("Example Game");

    fs::create_dir_all(&game_dir).expect("game dir");
    fs::write(game_dir.join("ExampleGame.exe"), b"game").expect("game exe");

    let candidates =
        discover_game_executable_candidates(&compatdata_root, "example-game", "Example Game", "");

    assert_eq!(
        candidates
            .first()
            .map(|path| path.file_name().and_then(|value| value.to_str())),
        Some(Some("ExampleGame.exe"))
    );
}

fn discovered_file_names(prefix: &Path, profile_name: &str, display_name: &str) -> Vec<String> {
    discover_game_executable_candidates(prefix, profile_name, display_name, "")
        .iter()
        .filter_map(|path| path.file_name().and_then(|value| value.to_str()))
        .map(str::to_owned)
        .collect()
}

#[test]
fn discovery_scans_game_folders_whose_names_contain_skip_terms() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let program_files = temp_dir.path().join("drive_c").join("Program Files");
    let games = [
        (
            "Crash Bandicoot N. Sane Trilogy",
            "CrashBandicootNSaneTrilogy.exe",
        ),
        ("Temple Run 2", "TempleRun2.exe"),
        ("Tempest Rising", "TempestRising.exe"),
        ("Catalogs Of Time", "CatalogsOfTime.exe"),
    ];
    for (folder, exe) in games {
        let game_dir = program_files.join(folder);
        fs::create_dir_all(&game_dir).expect("game dir");
        fs::write(game_dir.join(exe), b"game").expect("game exe");
    }

    let names = discovered_file_names(temp_dir.path(), "crash-bandicoot", "Crash Bandicoot");

    for (_, exe) in games {
        assert!(
            names.iter().any(|name| name == exe),
            "{exe} should be discovered, got {names:?}"
        );
    }
}

#[test]
fn discovery_skips_directories_named_only_by_skip_terms() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let game_dir = temp_dir
        .path()
        .join("drive_c")
        .join("Games")
        .join("Example Game");
    let skipped = [
        "_CommonRedist",
        "vcredist_x64",
        "DirectX 9",
        "Logs",
        "Temp",
        "CrashReporter",
        "Crash-Handler",
        "EasyAntiCheat",
    ];
    for folder in skipped {
        let dir = game_dir.join(folder);
        fs::create_dir_all(&dir).expect("skipped dir");
        fs::write(dir.join(format!("{}.exe", folder.replace(' ', ""))), b"x").expect("exe");
    }
    fs::write(game_dir.join("ExampleGame.exe"), b"game").expect("game exe");

    let names = discovered_file_names(temp_dir.path(), "example-game", "Example Game");

    assert_eq!(names, vec!["ExampleGame.exe".to_owned()]);
}

#[test]
fn should_skip_directory_matches_whole_tokens_only() {
    for name in [
        "temp",
        "TMP",
        "_CommonRedist",
        "vcredist_x86",
        "DirectX 9",
        "crash",
    ] {
        assert!(
            should_skip_directory(OsStr::new(name)),
            "{name} should be skipped"
        );
    }
    for name in [
        "Crash Bandicoot",
        "Temple Run",
        "Tempest Rising",
        "Contemporary",
        "Catalogs",
        "Supporters Club",
        "x64",
        "2015",
    ] {
        assert!(
            !should_skip_directory(OsStr::new(name)),
            "{name} should be scanned"
        );
    }
}

#[test]
fn discovery_ranks_game_named_crash_above_its_crash_handler() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let program_files = temp_dir.path().join("drive_c").join("Program Files");
    let game_dir = program_files.join("Crash Bandicoot N. Sane Trilogy");
    let tool_dir = program_files.join("Toolbox");
    fs::create_dir_all(&game_dir).expect("game dir");
    fs::create_dir_all(&tool_dir).expect("tool dir");
    fs::write(game_dir.join("CrashBandicootNSaneTrilogy.exe"), b"game").expect("game exe");
    fs::write(game_dir.join("UnityCrashHandler64.exe"), b"handler").expect("handler exe");
    fs::write(tool_dir.join("Toolbox.exe"), b"tool").expect("tool exe");

    let names = discovered_file_names(
        temp_dir.path(),
        "crash-bandicoot",
        "Crash Bandicoot N. Sane Trilogy",
    );

    assert_eq!(
        names,
        vec![
            "CrashBandicootNSaneTrilogy.exe".to_owned(),
            "Toolbox.exe".to_owned(),
            "UnityCrashHandler64.exe".to_owned(),
        ]
    );
}

#[test]
fn discovery_ranks_game_above_dependency_installers_beside_it() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let game_dir = temp_dir
        .path()
        .join("drive_c")
        .join("Games")
        .join("Red Dead Redemption 2");
    fs::create_dir_all(&game_dir).expect("game dir");
    fs::write(game_dir.join("RDR2.exe"), b"game").expect("game exe");
    fs::write(game_dir.join("vc_redist.x64.exe"), b"redist").expect("redist exe");
    fs::write(
        game_dir.join("PhysX_9.12.1031_SystemSoftware.exe"),
        b"physx",
    )
    .expect("physx exe");

    let names = discovered_file_names(
        temp_dir.path(),
        "red-dead-redemption-2",
        "Red Dead Redemption 2",
    );

    assert_eq!(
        names.first().map(String::as_str),
        Some("RDR2.exe"),
        "{names:?}"
    );
    assert_eq!(names.len(), 3, "{names:?}");
}

#[test]
fn discovery_ranks_games_whose_names_contain_suspicious_substrings_first() {
    for (folder, exe, profile) in [
        ("Dispatch", "Dispatch.exe", "dispatch"),
        ("Catalogs Of Time", "CatalogsOfTime.exe", "catalogs-of-time"),
    ] {
        let temp_dir = tempfile::tempdir().expect("temp dir");
        let program_files = temp_dir.path().join("drive_c").join("Program Files");
        let game_dir = program_files.join(folder);
        let tool_dir = program_files.join("Toolbox");
        fs::create_dir_all(&game_dir).expect("game dir");
        fs::create_dir_all(&tool_dir).expect("tool dir");
        fs::write(game_dir.join(exe), b"game").expect("game exe");
        fs::write(game_dir.join("unins000.exe"), b"uninstaller").expect("uninstaller exe");
        fs::write(tool_dir.join("Toolbox.exe"), b"tool").expect("tool exe");

        let names = discovered_file_names(temp_dir.path(), profile, folder);

        assert_eq!(names.first().map(String::as_str), Some(exe), "{names:?}");
        assert_eq!(
            names.last().map(String::as_str),
            Some("unins000.exe"),
            "{names:?}"
        );
    }
}

fn tokens(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

#[test]
fn stem_is_suspicious_ignores_terms_inside_the_games_own_name() {
    let crash = tokens(&["bandicoot", "crash", "sane", "trilogy"]);
    assert!(!stem_is_suspicious("crashbandicootnsanetrilogy", &crash));
    assert!(stem_is_suspicious("unitycrashhandler64", &crash));
    assert!(stem_is_suspicious("crashbandicootlauncher", &crash));
    assert!(stem_is_suspicious("crashbandicootsetup", &crash));

    let dispatch = tokens(&["dispatch"]);
    assert!(!stem_is_suspicious("dispatch", &dispatch));
    assert!(stem_is_suspicious("dispatchpatcher", &dispatch));

    assert!(stem_is_suspicious("crashhandler", &tokens(&["crash"])));

    let red_dead = tokens(&["dead", "red", "redemption"]);
    assert!(stem_is_suspicious("vc_redist.x64", &red_dead));
    assert!(!stem_is_suspicious("rdr2", &red_dead));
    assert!(!stem_is_suspicious("reddeadredemption", &red_dead));
    assert!(stem_is_suspicious("unins000", &[]));
    assert!(!stem_is_suspicious("examplegame", &tokens(&["example"])));
}

#[test]
fn directories_are_suspicious_matches_whole_tokens_of_directory_names() {
    let exe = |dirs: &[&str]| {
        let mut path = PathBuf::from("/prefix/drive_c");
        path.extend(dirs);
        path.join("Game.exe")
    };
    let none: &[String] = &[];

    for dirs in [
        &["Program Files", "Ubisoft Game Launcher"][..],
        &["Games", "Example", "EasyAntiCheat_EOS"][..],
        &["Games", "Example", "Anti-Cheat"][..],
        &["Games", "Example", "_CommonRedist"][..],
        &["Games", "Support"][..],
    ] {
        assert!(directories_are_suspicious(&exe(dirs), none), "{dirs:?}");
    }
    for dirs in [
        &["Program Files", "Supporters Club"][..],
        &["Games", "Launchers Of Doom"][..],
        &["Games", "Dispatch"][..],
    ] {
        assert!(!directories_are_suspicious(&exe(dirs), none), "{dirs:?}");
    }

    let crash_game = exe(&["Program Files", "Crash Bandicoot"]);
    assert!(directories_are_suspicious(&crash_game, none));
    assert!(!directories_are_suspicious(
        &crash_game,
        &tokens(&["bandicoot", "crash"])
    ));
}
