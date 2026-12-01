use std::fs;
use std::os::unix::fs::symlink;

use tempfile::tempdir;

use super::super::executable::{detect_game_executable, ExecutableDetection};

fn touch(root: &std::path::Path, files: &[&str]) {
    for file in files {
        let path = root.join(file);
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(path, b"x").expect("file");
    }
}

fn detect(root: &std::path::Path, name: &str, dir: &str) -> ExecutableDetection {
    detect_game_executable(root, name, dir)
}

#[test]
fn single_exe_wins_and_path_is_not_canonicalized() {
    let root = tempdir().expect("root");
    touch(root.path(), &["bin/Anything.exe"]);

    assert_eq!(
        detect(root.path(), "Game", "Game"),
        ExecutableDetection::Detected(root.path().join("bin/Anything.exe"))
    );
}

#[test]
fn no_exe_is_no_windows_executable() {
    let root = tempdir().expect("root");
    touch(root.path(), &["game.x86_64", "lib/libfoo.so", "readme.txt"]);

    assert_eq!(
        detect(root.path(), "Game", "Game"),
        ExecutableDetection::NoWindowsExecutable
    );
}

#[test]
fn only_denylisted_exes_are_ambiguous() {
    let root = tempdir().expect("root");
    touch(root.path(), &["unins000.exe", "setup.exe"]);

    assert_eq!(
        detect(root.path(), "Game", "Game"),
        ExecutableDetection::Ambiguous
    );
}

#[test]
fn prefers_name_match_and_ignores_denylisted() {
    let root = tempdir().expect("root");
    touch(
        root.path(),
        &[
            "Cool Game.exe",
            "Launcher.exe",
            "unins000.exe",
            "UnityCrashHandler64.exe",
            "setup.exe",
            "dxwebsetup.exe",
            "start_protected_game.exe",
            "UE4PrereqSetup_x64.exe",
        ],
    );

    assert_eq!(
        detect(root.path(), "Cool Game", "CoolGame"),
        ExecutableDetection::Detected(root.path().join("Cool Game.exe"))
    );
}

#[test]
fn unmatched_ties_at_the_same_depth_are_ambiguous() {
    let root = tempdir().expect("root");
    touch(root.path(), &["alpha.exe", "beta.exe"]);

    assert_eq!(
        detect(root.path(), "Game", "Game"),
        ExecutableDetection::Ambiguous
    );
}

#[test]
fn unmatched_candidates_fall_back_to_the_unique_shallowest() {
    let root = tempdir().expect("root");
    touch(root.path(), &["alpha.exe", "deep/beta.exe"]);

    assert_eq!(
        detect(root.path(), "Game", "Game"),
        ExecutableDetection::Detected(root.path().join("alpha.exe"))
    );
}

#[test]
fn several_name_matches_at_one_depth_are_ambiguous() {
    let root = tempdir().expect("root");
    touch(root.path(), &["a/game.exe", "b/Game-Win64-Shipping.exe"]);

    assert_eq!(
        detect(root.path(), "Game", "Game"),
        ExecutableDetection::Ambiguous
    );
}

#[test]
fn unreal_layout_prefers_the_shallow_root_exe() {
    let root = tempdir().expect("root");
    touch(
        root.path(),
        &["Game.exe", "Game/Binaries/Win64/Game-Win64-Shipping.exe"],
    );

    assert_eq!(
        detect(root.path(), "Game", "Game"),
        ExecutableDetection::Detected(root.path().join("Game.exe"))
    );
}

#[test]
fn symlinked_dirs_and_files_are_not_followed() {
    let root = tempdir().expect("root");
    let outside = tempdir().expect("outside");
    touch(outside.path(), &["Evil.exe"]);
    symlink(outside.path(), root.path().join("linked_dir")).expect("dir link");
    symlink(
        outside.path().join("Evil.exe"),
        root.path().join("Link.exe"),
    )
    .expect("file link");

    assert_eq!(
        detect(root.path(), "Game", "Game"),
        ExecutableDetection::NoWindowsExecutable
    );
}

#[test]
fn redistributable_and_hidden_dirs_are_skipped() {
    let root = tempdir().expect("root");
    touch(
        root.path(),
        &[
            "_CommonRedist/vcredist/vc.exe",
            "Engine/Binaries/engine.exe",
            ".hidden/game.exe",
        ],
    );

    assert_eq!(
        detect(root.path(), "Game", "Game"),
        ExecutableDetection::NoWindowsExecutable
    );
}

#[test]
fn depth_limit_is_four_levels() {
    let root = tempdir().expect("root");
    touch(root.path(), &["a/b/c/deep.exe"]);
    assert_eq!(
        detect(root.path(), "Game", "Game"),
        ExecutableDetection::Detected(root.path().join("a/b/c/deep.exe"))
    );

    let too_deep = tempdir().expect("too deep");
    touch(too_deep.path(), &["a/b/c/d/deep.exe"]);
    assert_eq!(
        detect(too_deep.path(), "Game", "Game"),
        ExecutableDetection::NoWindowsExecutable
    );
}

/// Creates `aaa_filler/` with enough files that the walk hits the entry cap
/// before reaching any sibling directory sorted after it.
fn fill_past_the_entry_cap(root: &std::path::Path) {
    let filler = root.join("aaa_filler");
    fs::create_dir_all(&filler).expect("filler");
    for index in 0..4100 {
        fs::write(filler.join(format!("f{index:05}.dat")), b"").expect("filler file");
    }
}

#[test]
fn entry_cap_without_candidates_is_ambiguous() {
    let root = tempdir().expect("root");
    fill_past_the_entry_cap(root.path());
    // Sorts after the filler directory, so it is only reached past the cap.
    touch(root.path(), &["zzz_late/game.exe"]);

    assert_eq!(
        detect(root.path(), "Game", "Game"),
        ExecutableDetection::Ambiguous
    );
}

#[test]
fn entry_cap_trusts_only_a_unique_name_match() {
    let matched = tempdir().expect("matched");
    fill_past_the_entry_cap(matched.path());
    touch(matched.path(), &["Game.exe", "other.exe"]);
    assert_eq!(
        detect(matched.path(), "Game", "Game"),
        ExecutableDetection::Detected(matched.path().join("Game.exe"))
    );

    let unmatched = tempdir().expect("unmatched");
    fill_past_the_entry_cap(unmatched.path());
    touch(unmatched.path(), &["alpha.exe"]);
    assert_eq!(
        detect(unmatched.path(), "Game", "Game"),
        ExecutableDetection::Ambiguous
    );
}

#[test]
fn only_the_denylist_removes_the_installer_candidate() {
    let root = tempdir().expect("root");
    touch(root.path(), &["unins000.exe", "Real.exe"]);

    assert_eq!(
        detect(root.path(), "Zzz", "Zzz"),
        ExecutableDetection::Detected(root.path().join("Real.exe"))
    );
}

#[test]
fn denylisted_shallow_exe_does_not_beat_a_deeper_real_one() {
    let root = tempdir().expect("root");
    touch(root.path(), &["setup.exe", "a/b.exe"]);

    assert_eq!(
        detect(root.path(), "Game", "Game"),
        ExecutableDetection::Detected(root.path().join("a/b.exe"))
    );
}

#[test]
fn name_match_waives_the_fragment_denylist() {
    let root = tempdir().expect("root");
    touch(root.path(), &["Launcher.exe", "bin/Crashlands.exe"]);

    assert_eq!(
        detect(root.path(), "Crashlands", "Crashlands"),
        ExecutableDetection::Detected(root.path().join("bin/Crashlands.exe"))
    );
}

#[test]
fn exact_and_prefix_denies_apply_even_to_name_matches() {
    let root = tempdir().expect("root");
    touch(root.path(), &["unins000.exe", "Other.exe"]);

    assert_eq!(
        detect(root.path(), "unins000", "unins000"),
        ExecutableDetection::Detected(root.path().join("Other.exe"))
    );
}

#[test]
fn short_stems_match_only_by_equality() {
    let root = tempdir().expect("root");
    touch(root.path(), &["ue.exe", "Real.exe"]);

    // "ue" is contained in "bluesky" but too short to match by containment.
    assert_eq!(
        detect(root.path(), "Blue Sky", "BlueSky"),
        ExecutableDetection::Ambiguous
    );
    assert_eq!(
        detect(root.path(), "UE", "UE"),
        ExecutableDetection::Detected(root.path().join("ue.exe"))
    );
}
