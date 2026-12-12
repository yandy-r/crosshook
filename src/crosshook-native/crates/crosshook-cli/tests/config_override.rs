use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use crosshook_core::metadata::MetadataStore;
use serde_json::Value;

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_crosshook"))
        .env_clear()
        .current_dir(root)
        .env("HOME", root.join("home"))
        .env("XDG_CONFIG_HOME", root.join("home/.config"))
        .env("XDG_DATA_HOME", root.join("home/.local/share"))
        .env("XDG_STATE_HOME", root.join("home/.local/state"))
        .env("PATH", "/usr/bin:/bin")
        .args(args)
        .output()
        .expect("run CLI")
}

fn native_profile(dir: &Path, executable: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("example.toml"),
        format!("[game]\nexecutable_path = '{executable}'\n[launch]\nmethod = 'native'\n"),
    )
    .unwrap();
}

#[test]
fn launch_reads_settings_from_the_named_file_and_isolates_alternate_profiles() {
    if Path::new("/.flatpak-info").exists() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    native_profile(&root.join("home/.config/crosshook/profiles"), "/bin/false");
    native_profile(&root.join("other-profiles"), "/bin/true");
    fs::write(
        root.join("custom.toml"),
        "profiles_directory = 'other-profiles'\n",
    )
    .unwrap();

    let args = ["--config", "custom.toml", "launch", "--profile", "example"];
    let output = run(root, &args);
    assert!(output.status.success(), "{output:?}");

    let marker = "malformed-settings-test-value";
    fs::write(
        root.join("home/.config/crosshook/settings.toml"),
        format!("profiles_directory = [ '{marker}'"),
    )
    .unwrap();
    let output = run(root, &args);
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("warning: launch history is disabled"),
        "{stderr}"
    );
    assert!(!stderr.contains(marker), "{stderr}");

    let store = MetadataStore::with_path(&root.join("home/.local/share/crosshook/metadata.db"))
        .expect("open CLI metadata");
    assert!(store
        .query_launch_history_for_profile("example", 10)
        .unwrap()
        .is_empty());
}

#[test]
fn config_defaults_to_the_installed_profiles_and_profile_dir_can_override_it() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    native_profile(&root.join("home/.config/crosshook/profiles"), "/bin/true");
    native_profile(&root.join("other-profiles"), "/bin/false");
    fs::create_dir(root.join("configs")).unwrap();
    fs::write(
        root.join("configs/custom.toml"),
        "auto_load_last_profile = true\n",
    )
    .unwrap();

    let output = run(
        root,
        &["status", "--json", "--config", "configs/custom.toml"],
    );
    assert!(output.status.success(), "{output:?}");
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["profiles"]["names"], serde_json::json!(["example"]));
    assert_eq!(json["settings"]["auto_load_last_profile"], true);

    let output = run(
        root,
        &[
            "launch",
            "--dry-run",
            "--profile",
            "example",
            "--config",
            "configs/custom.toml",
            "--profile-dir",
            "other-profiles",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("/bin/false"));
}

#[test]
fn explicit_invalid_config_files_fail_instead_of_loading_default_settings() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("invalid.toml"), "profiles_directory = [").unwrap();
    for path in ["missing.toml", "invalid.toml", "."] {
        let output = run(root.path(), &["--config", path, "profile", "list"]);
        assert_eq!(output.status.code(), Some(1), "{path}: {output:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("settings load"));
    }
}

#[test]
fn profile_and_diagnostics_use_the_same_selected_settings() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    native_profile(&root.join("other-profiles"), "/bin/true");
    fs::create_dir(root.join("bundles")).unwrap();
    fs::write(
        root.join("custom.toml"),
        "profiles_directory = 'other-profiles'\n",
    )
    .unwrap();

    let output = run(
        root,
        &["--config", "custom.toml", "profile", "list", "--json"],
    );
    assert!(output.status.success(), "{output:?}");
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["profiles"], serde_json::json!(["example"]));

    let output = run(
        root,
        &[
            "diagnostics",
            "export",
            "--config",
            "custom.toml",
            "--output",
            "bundles",
            "--json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["summary"]["profile_count"], 1);
    let archive = Command::new("tar")
        .current_dir(root)
        .args([
            "--wildcards",
            "-xOf",
            json["archive_path"].as_str().unwrap(),
            "*/settings.toml",
        ])
        .output()
        .expect("read the bundled settings");
    assert!(archive.status.success(), "{archive:?}");
    assert!(String::from_utf8_lossy(&archive.stdout).contains("other-profiles"));
}

const LEGACY_PROFILE: &str =
    "GamePath=Z:\\games\\elden-ring\\eldenring.exe\nLaunchMethod=proton_run\n";

fn import_revision_sources(root: &Path, name: &str) -> Vec<String> {
    let store = MetadataStore::with_path(&root.join("home/.local/share/crosshook/metadata.db"))
        .expect("open CLI metadata");
    let Some(profile_id) = store.lookup_profile_id(name).unwrap() else {
        return Vec::new();
    };
    store
        .list_config_revisions(&profile_id, None)
        .unwrap()
        .into_iter()
        .map(|row| row.source)
        .collect()
}

#[test]
fn profile_import_goes_through_the_writer_and_records_an_import_revision() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    fs::write(root.join("elden-ring.profile"), LEGACY_PROFILE).unwrap();

    let args = [
        "profile",
        "import",
        "--legacy-path",
        "elden-ring.profile",
        "--json",
    ];
    let output = run(root, &args);
    assert!(output.status.success(), "{output:?}");
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["profile_name"], "elden-ring");
    let saved = root.join("home/.config/crosshook/profiles/elden-ring.toml");
    let imported = fs::read(&saved).unwrap();
    assert_eq!(import_revision_sources(root, "elden-ring"), ["import"]);

    // Import never overwrites.
    let output = run(root, &args);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(fs::read(&saved).unwrap(), imported);
}

#[test]
fn profile_import_refuses_symlinks_and_other_extensions_before_any_write() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    fs::write(root.join("real.profile"), LEGACY_PROFILE).unwrap();
    std::os::unix::fs::symlink(root.join("real.profile"), root.join("link.profile")).unwrap();
    fs::write(root.join("game.txt"), LEGACY_PROFILE).unwrap();

    for file in ["link.profile", "game.txt"] {
        let output = run(root, &["profile", "import", "--legacy-path", file]);
        assert_eq!(output.status.code(), Some(1), "{file}: {output:?}");
    }
    let profiles = root.join("home/.config/crosshook/profiles");
    for name in ["link.toml", "real.toml", "game.toml"] {
        assert!(!profiles.join(name).exists(), "{name}");
    }
}

#[test]
fn profile_import_into_an_alternate_directory_records_no_history() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    fs::write(root.join("elden-ring.profile"), LEGACY_PROFILE).unwrap();
    fs::write(
        root.join("custom.toml"),
        "profiles_directory = 'other-profiles'\n",
    )
    .unwrap();

    let output = run(
        root,
        &[
            "--config",
            "custom.toml",
            "profile",
            "import",
            "--legacy-path",
            "elden-ring.profile",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert!(root.join("other-profiles/elden-ring.toml").exists());
    assert!(import_revision_sources(root, "elden-ring").is_empty());
}
