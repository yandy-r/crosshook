use std::fs;
use std::os::unix::fs::symlink;

use super::super::{scan_libraries, SteamAppSkipReason};
use super::Library;

#[test]
fn install_dir_linked_to_common_itself_is_invalid() {
    let library = Library::new();
    symlink(".", library.common().join("Game")).expect("link");
    library.write_manifest("9", "9", "Game", "Game", 4);

    let scan = scan_libraries(&[], &[library.as_steam_library()]);

    assert!(scan.games.is_empty());
    assert_eq!(scan.skipped.len(), 1);
    assert_eq!(scan.skipped[0].reason, SteamAppSkipReason::InvalidManifest);
}

#[test]
fn install_dir_linked_to_a_sibling_is_invalid() {
    let library = Library::new();
    library.write_game_files("Other", &["other.exe"]);
    symlink("../common/Other", library.common().join("Game")).expect("link");
    library.write_manifest("9", "9", "Game", "Game", 4);

    let scan = scan_libraries(&[], &[library.as_steam_library()]);

    assert!(scan.games.is_empty());
    assert_eq!(scan.skipped.len(), 1);
    assert_eq!(scan.skipped[0].reason, SteamAppSkipReason::InvalidManifest);
}

#[test]
fn install_dir_is_the_canonical_path() {
    let library = Library::new();
    library.install_game("9", "Game", "Game", &["game.exe"]);

    let scan = scan_libraries(&[], &[library.as_steam_library()]);

    assert_eq!(scan.games.len(), 1);
    assert_eq!(
        scan.games[0].install_dir,
        fs::canonicalize(library.common().join("Game")).expect("canonical")
    );
}

#[test]
fn games_with_equal_names_sort_by_numeric_app_id() {
    let library = Library::new();
    library.install_game("10", "Same", "D10", &["a.exe"]);
    library.install_game("9", "Same", "D9", &["a.exe"]);

    let scan = scan_libraries(&[], &[library.as_steam_library()]);

    let order: Vec<_> = scan.games.iter().map(|game| game.app_id.as_str()).collect();
    assert_eq!(order, ["9", "10"]);
}
