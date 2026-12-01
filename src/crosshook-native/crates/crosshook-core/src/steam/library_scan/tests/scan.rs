use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use tempfile::tempdir;

use super::super::manifest_entry::MAX_MANIFEST_BYTES;
use super::super::{scan_libraries, SkippedSteamApp, SteamAppSkipReason, SteamLibraryScan};
use super::{create_tool, write_steam_config, Library};

fn scan(libraries: &[&Library]) -> SteamLibraryScan {
    let libraries: Vec<_> = libraries.iter().map(|lib| lib.as_steam_library()).collect();
    scan_libraries(&[], &libraries)
}

fn skipped_reasons(scan: &SteamLibraryScan) -> Vec<(String, SteamAppSkipReason)> {
    scan.skipped
        .iter()
        .map(|app| (app.app_id.clone(), app.reason))
        .collect()
}

#[test]
fn lists_fully_installed_game_with_executable_and_compatdata() {
    let library = Library::new();
    library.install_game(
        "12345",
        "Cool Game",
        "CoolGame",
        &["CoolGame.exe", "data.pak"],
    );

    let scan = scan(&[&library]);

    assert!(scan.skipped.is_empty(), "{:?}", scan.skipped);
    let [game] = scan.games.as_slice() else {
        panic!("expected one game: {:?}", scan.games);
    };
    assert_eq!(game.app_id, "12345");
    assert_eq!(game.name, "Cool Game");
    assert_eq!(game.install_dir, library.common().join("CoolGame"));
    assert_eq!(game.library_path, library.root());
    assert_eq!(
        game.compatdata_path,
        library.steamapps().join("compatdata/12345")
    );
    assert_eq!(
        game.executable_path,
        Some(library.common().join("CoolGame/CoolGame.exe"))
    );
    assert_eq!(game.proton_path, None);
}

#[test]
fn name_falls_back_to_install_dir_and_values_are_trimmed() {
    let library = Library::new();
    fs::write(
        library.steamapps().join("appmanifest_77.acf"),
        "\"AppState\" { \"appid\" \" 77 \" \"installdir\" \" Dir \" \"StateFlags\" \"4\" }",
    )
    .expect("manifest");
    library.write_game_files("Dir", &["a.exe"]);

    let scan = scan(&[&library]);

    assert_eq!(scan.games.len(), 1, "{:?}", scan.skipped);
    assert_eq!(scan.games[0].app_id, "77");
    assert_eq!(scan.games[0].name, "Dir");
}

#[test]
fn partially_installed_and_missing_flags_are_not_fully_installed() {
    let library = Library::new();
    library.write_manifest("1", "1", "Updating", "Updating", 1026);
    library.write_game_files("Updating", &["u.exe"]);
    fs::write(
        library.steamapps().join("appmanifest_2.acf"),
        "\"AppState\" { \"appid\" \"2\" \"name\" \"NoFlags\" \"installdir\" \"NoFlags\" }",
    )
    .expect("manifest");
    library.write_game_files("NoFlags", &["n.exe"]);

    let scan = scan(&[&library]);

    assert!(scan.games.is_empty());
    assert_eq!(
        skipped_reasons(&scan),
        vec![
            ("1".to_string(), SteamAppSkipReason::NotFullyInstalled),
            ("2".to_string(), SteamAppSkipReason::NotFullyInstalled),
        ]
    );
}

#[test]
fn tools_are_skipped_by_id_and_by_name() {
    let library = Library::new();
    library.install_game("1493710", "Whatever", "Tool1", &["t.exe"]);
    library.install_game("999001", "Proton 9.0", "Tool2", &["t.exe"]);
    library.install_game(
        "999002",
        "Steam Linux Runtime 3.0 (sniper)",
        "Tool3",
        &["t.exe"],
    );

    let scan = scan(&[&library]);

    assert!(scan.games.is_empty());
    assert_eq!(scan.skipped.len(), 3);
    assert!(scan
        .skipped
        .iter()
        .all(|app| app.reason == SteamAppSkipReason::Tool));
}

#[test]
fn native_linux_game_is_skipped() {
    let library = Library::new();
    library.install_game("55", "Native", "Native", &["game.x86_64", "lib/x.so"]);

    let scan = scan(&[&library]);

    assert!(scan.games.is_empty());
    assert_eq!(
        scan.skipped,
        vec![SkippedSteamApp {
            app_id: "55".to_string(),
            name: "Native".to_string(),
            reason: SteamAppSkipReason::NativeLinux,
        }]
    );
}

#[test]
fn ambiguous_executable_still_lists_the_game_without_one() {
    let library = Library::new();
    library.install_game("66", "Pick", "Pick", &["alpha.exe", "beta.exe"]);

    let scan = scan(&[&library]);

    assert_eq!(scan.games.len(), 1);
    assert_eq!(scan.games[0].executable_path, None);
}

#[test]
fn unsafe_install_dirs_are_invalid_manifests() {
    let library = Library::new();
    fs::create_dir_all(library.steamapps().join("common/a/b")).expect("nested");
    for (id, install_dir) in [
        ("1", "../../etc"),
        ("2", "a/b"),
        ("3", "/abs"),
        ("4", ""),
        ("5", "."),
        ("6", ".."),
    ] {
        library.write_manifest(id, id, "Bad", install_dir, 4);
    }

    let scan = scan(&[&library]);

    assert!(scan.games.is_empty());
    assert_eq!(scan.skipped.len(), 6);
    assert!(scan
        .skipped
        .iter()
        .all(|app| app.reason == SteamAppSkipReason::InvalidManifest));
}

#[test]
fn missing_install_dir_is_an_invalid_manifest() {
    let library = Library::new();
    library.write_manifest("8", "8", "Gone", "Gone", 4);

    let scan = scan(&[&library]);

    assert_eq!(
        skipped_reasons(&scan),
        vec![("8".to_string(), SteamAppSkipReason::InvalidManifest)]
    );
}

#[test]
fn install_dir_symlinked_outside_common_is_invalid() {
    let library = Library::new();
    let outside = tempdir().expect("outside");
    fs::write(outside.path().join("evil.exe"), b"x").expect("exe");
    symlink(outside.path(), library.common().join("Game")).expect("link");
    library.write_manifest("9", "9", "Game", "Game", 4);

    let scan = scan(&[&library]);

    assert!(scan.games.is_empty());
    assert_eq!(
        skipped_reasons(&scan),
        vec![("9".to_string(), SteamAppSkipReason::InvalidManifest)]
    );
}

#[test]
fn bad_and_mismatched_app_ids_are_invalid_manifests() {
    let library = Library::new();
    library.write_manifest("12a", "12a", "Letters", "Letters", 4);
    library.write_game_files("Letters", &["a.exe"]);
    library.write_manifest("100", "200", "Mismatch", "Mismatch", 4);
    library.write_game_files("Mismatch", &["a.exe"]);
    library.write_manifest("300", "", "Empty", "Empty", 4);
    library.write_game_files("Empty", &["a.exe"]);

    let scan = scan(&[&library]);

    assert!(scan.games.is_empty());
    assert_eq!(scan.skipped.len(), 3);
    assert!(scan
        .skipped
        .iter()
        .all(|app| app.reason == SteamAppSkipReason::InvalidManifest));
}

#[test]
fn oversized_manifest_is_invalid_without_leaking_content() {
    let library = Library::new();
    let filler = "x".repeat(MAX_MANIFEST_BYTES as usize);
    fs::write(
        library.steamapps().join("appmanifest_10.acf"),
        format!("\"AppState\" {{ \"appid\" \"10\" \"junk\" \"{filler}\" }}"),
    )
    .expect("manifest");

    let scan = scan(&[&library]);

    assert!(scan.games.is_empty());
    assert_eq!(
        scan.skipped,
        vec![SkippedSteamApp {
            app_id: String::new(),
            name: "appmanifest_10.acf".to_string(),
            reason: SteamAppSkipReason::InvalidManifest,
        }]
    );
    assert!(scan.diagnostics.iter().all(|line| !line.contains("xxxx")));
}

#[test]
fn malformed_manifest_is_invalid() {
    let library = Library::new();
    fs::write(
        library.steamapps().join("appmanifest_11.acf"),
        "\"AppState\" { \"appid\" ",
    )
    .expect("manifest");

    let scan = scan(&[&library]);

    assert_eq!(
        skipped_reasons(&scan),
        vec![(String::new(), SteamAppSkipReason::InvalidManifest)]
    );
}

#[test]
fn symlinked_and_fifo_manifests_are_not_listed() {
    let library = Library::new();
    let outside = tempdir().expect("outside");
    let target = outside.path().join("real.acf");
    fs::write(
        &target,
        "\"AppState\" { \"appid\" \"21\" \"name\" \"L\" \"installdir\" \"L\" \"StateFlags\" \"4\" }",
    )
    .expect("target");
    library.write_game_files("L", &["l.exe"]);
    symlink(&target, library.steamapps().join("appmanifest_21.acf")).expect("link");
    nix::unistd::mkfifo(
        &library.steamapps().join("appmanifest_22.acf"),
        nix::sys::stat::Mode::S_IRWXU,
    )
    .expect("fifo");

    let scan = scan(&[&library]);

    assert!(scan.games.is_empty());
    assert!(scan.skipped.is_empty());
}

#[test]
fn same_app_id_in_two_libraries_yields_one_game_and_a_duplicate() {
    let first = Library::new();
    let second = Library::new();
    first.install_game("31", "Twice", "Twice", &["t.exe"]);
    second.install_game("31", "Twice", "Twice", &["t.exe"]);

    let scan = scan(&[&first, &second]);

    assert_eq!(scan.games.len(), 1);
    assert_eq!(scan.games[0].library_path, first.root());
    assert_eq!(
        skipped_reasons(&scan),
        vec![("31".to_string(), SteamAppSkipReason::Duplicate)]
    );
}

#[test]
fn games_are_sorted_by_lowercase_name_then_app_id() {
    let library = Library::new();
    library.install_game("3", "beta", "B3", &["a.exe"]);
    library.install_game("2", "Alpha", "A2", &["a.exe"]);
    library.install_game("1", "alpha", "A1", &["a.exe"]);

    let scan = scan(&[&library]);

    let order: Vec<_> = scan.games.iter().map(|game| game.app_id.as_str()).collect();
    assert_eq!(order, ["1", "2", "3"]);
}

#[test]
fn proton_is_resolved_from_compat_tool_mapping() {
    let steam_root = tempdir().expect("steam root");
    let library = Library::new();
    library.install_game("41", "Mapped", "Mapped", &["m.exe"]);
    library.install_game("42", "Unmapped", "Unmapped", &["u.exe"]);
    let tool = steam_root.path().join("compatibilitytools.d/GE-Proton-9-4");
    create_tool(&tool);
    write_steam_config(
        steam_root.path(),
        r#""root" { "CompatToolMapping" { "41" { "name" "GE-Proton-9-4" } } }"#,
    );

    let steam_roots: Vec<PathBuf> = vec![steam_root.path().to_path_buf()];
    let tool = tool.canonicalize().expect("canonical tool dir");
    let scan = scan_libraries(&steam_roots, &[library.as_steam_library()]);

    let proton_by_id = |id: &str| {
        scan.games
            .iter()
            .find(|game| game.app_id == id)
            .expect("game")
            .proton_path
            .clone()
    };
    assert_eq!(proton_by_id("41"), Some(tool.join("proton")));
    assert_eq!(proton_by_id("42"), None);
}
