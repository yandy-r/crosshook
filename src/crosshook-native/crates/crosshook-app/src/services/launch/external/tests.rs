//! [`RegistryVdfSource`] against a temporary home: inotify wakes the watch
//! only for `registry.vdf` writes. Each wait has a guard timeout; nothing
//! sleeps.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::time::Duration;

use tokio::time::timeout;

use super::{RegistryVdfSource, RunningAppsSource};

const GUARD: Duration = Duration::from_secs(5);

fn registry(running: &str) -> String {
    format!(
        r#""Registry" {{ "HKCU" {{ "Software" {{ "Valve" {{ "Steam" {{
            "apps" {{ "{running}" {{ "Running" "1" }} }}
        }} }} }} }} }}"#
    )
}

fn ids(values: &[&str]) -> Option<BTreeSet<String>> {
    Some(values.iter().map(|value| (*value).to_string()).collect())
}

fn write_atomically(dir: &Path, content: &str) {
    let tmp = dir.join("registry.vdf.tmp");
    fs::write(&tmp, content).unwrap();
    fs::rename(&tmp, dir.join("registry.vdf")).unwrap();
}

#[tokio::test]
async fn no_steam_directory_is_not_found() {
    let home = tempfile::tempdir().unwrap();
    let error = RegistryVdfSource::open(home.path())
        .err()
        .expect("no source");
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    assert!(!error.to_string().contains('/'));
}

#[tokio::test]
async fn first_change_is_immediate_then_registry_writes_wake_the_watch() {
    let home = tempfile::tempdir().unwrap();
    let steam = home.path().join(".steam");
    fs::create_dir(&steam).unwrap();
    let mut source = RegistryVdfSource::open(home.path()).unwrap();
    let reader = source.reader();

    timeout(GUARD, source.changed()).await.unwrap().unwrap();
    assert_eq!(reader(), ids(&[]), "no registry.vdf yet: nothing runs");

    // An unrelated file does not wake the watch; the in-place write does.
    fs::write(steam.join("other.vdf"), "x").unwrap();
    fs::write(steam.join("registry.vdf"), registry("440")).unwrap();
    timeout(GUARD, source.changed()).await.unwrap().unwrap();
    assert_eq!(reader(), ids(&["440"]));

    // A rename into place (temp file then rename) wakes it too.
    write_atomically(&steam, &registry("570"));
    timeout(GUARD, source.changed()).await.unwrap().unwrap();
    assert_eq!(reader(), ids(&["570"]));
}

#[tokio::test]
async fn flatpak_steam_directory_is_watched() {
    let home = tempfile::tempdir().unwrap();
    let steam = home.path().join(".var/app/com.valvesoftware.Steam/.steam");
    fs::create_dir_all(&steam).unwrap();
    fs::write(steam.join("registry.vdf"), registry("730")).unwrap();
    let mut source = RegistryVdfSource::open(home.path()).unwrap();
    timeout(GUARD, source.changed()).await.unwrap().unwrap();
    assert_eq!(source.reader()(), ids(&["730"]));
}

#[tokio::test]
async fn malformed_registry_reads_as_unknown() {
    let home = tempfile::tempdir().unwrap();
    let steam = home.path().join(".steam");
    fs::create_dir(&steam).unwrap();
    fs::write(steam.join("registry.vdf"), "\"Registry\" {").unwrap();
    let source = RegistryVdfSource::open(home.path()).unwrap();
    assert_eq!(source.reader()(), None);
}
