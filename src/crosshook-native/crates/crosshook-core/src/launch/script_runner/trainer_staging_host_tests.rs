//! CopyToPrefix staging of a trainer visible only on the host (YAN-1877).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::super::trainer_staging_host::{choose_staging_route, stage_on_host_with, StagingRoute};
use super::{stage_trainer_into_prefix_with, STAGED_TRAINER_ROOT};
use crate::platform::FakeHostPathProbe;

const HOST_ONLY_TRAINER: &str = "/crosshook-yan1877-host-only/trainers/MyTrainer.exe";

#[test]
fn a_trainer_visible_only_on_the_host_is_staged_on_the_host_under_flatpak() {
    assert!(!Path::new(HOST_ONLY_TRAINER).exists());
    let probe = FakeHostPathProbe::default().with_file(HOST_ONLY_TRAINER);
    assert_eq!(
        choose_staging_route(Path::new(HOST_ONLY_TRAINER), &probe, true),
        StagingRoute::Host
    );
}

#[test]
fn a_trainer_the_sandbox_sees_keeps_the_sandbox_route() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let trainer = temp_dir.path().join("MyTrainer.exe");
    fs::write(&trainer, b"trainer").expect("trainer");
    let probe = FakeHostPathProbe::default().with_file(&trainer.to_string_lossy());
    assert_eq!(
        choose_staging_route(&trainer, &probe, true),
        StagingRoute::Sandbox
    );
    assert_eq!(
        choose_staging_route(&trainer, &probe, false),
        StagingRoute::Sandbox
    );
}

#[test]
fn outside_flatpak_or_missing_on_the_host_keeps_the_sandbox_route() {
    let probe = FakeHostPathProbe::default().with_file(HOST_ONLY_TRAINER);
    assert_eq!(
        choose_staging_route(Path::new(HOST_ONLY_TRAINER), &probe, false),
        StagingRoute::Sandbox
    );
    assert_eq!(
        choose_staging_route(
            Path::new(HOST_ONLY_TRAINER),
            &FakeHostPathProbe::default(),
            true
        ),
        StagingRoute::Sandbox
    );
}

#[test]
fn sandbox_route_errors_for_a_missing_trainer_are_unchanged() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let error = stage_trainer_into_prefix_with(
        temp_dir.path(),
        Path::new(HOST_ONLY_TRAINER),
        &FakeHostPathProbe::default(),
        true,
    )
    .expect_err("missing trainer");
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}

/// A trainer directory with every kind of entry the staging rules care about.
fn build_trainer_source(root: &Path) -> PathBuf {
    let source = root.join("source");
    fs::create_dir_all(source.join("assets/nested")).expect("assets");
    fs::create_dir_all(source.join("ignored-dir")).expect("ignored dir");
    fs::write(source.join("MyTrainer.exe"), b"trainer").expect("trainer");
    fs::write(source.join("helper.DLL"), b"dll").expect("dll");
    fs::write(source.join("settings.json"), b"{}").expect("json");
    fs::write(source.join(".hidden.ini"), b"ini").expect("hidden ini");
    fs::write(source.join("readme.txt"), b"txt").expect("txt");
    fs::write(source.join("noextension"), b"none").expect("no extension");
    fs::write(source.join("assets/icon.png"), b"png").expect("asset");
    fs::write(source.join("assets/nested/deep.bin"), b"bin").expect("nested asset");
    fs::write(source.join("ignored-dir/skip.dll"), b"skip").expect("ignored");
    #[cfg(unix)]
    {
        let outside = root.join("outside.dll");
        fs::write(&outside, b"outside").expect("outside");
        std::os::unix::fs::symlink(&outside, source.join("linked.dll")).expect("top link");
        std::os::unix::fs::symlink(&outside, source.join("assets/linked.dll"))
            .expect("nested link");
    }
    source
}

/// Relative path → contents of every regular file under `root`.
fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(dir).expect("read dir") {
            let path = entry.expect("entry").path();
            let meta = fs::symlink_metadata(&path).expect("metadata");
            let relative = path
                .strip_prefix(base)
                .expect("relative")
                .to_string_lossy()
                .into_owned();
            if meta.is_dir() {
                walk(base, &path, out);
            } else if meta.file_type().is_symlink() {
                out.insert(format!("{relative} -> symlink"), Vec::new());
            } else {
                out.insert(relative, fs::read(&path).expect("read"));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

#[test]
fn host_staging_script_matches_the_sandbox_staging_result() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let source = build_trainer_source(temp_dir.path());
    let trainer = source.join("MyTrainer.exe");

    let sandbox_prefix = temp_dir.path().join("sandbox-prefix");
    let host_prefix = temp_dir.path().join("host-prefix");
    fs::create_dir_all(&sandbox_prefix).expect("sandbox prefix");
    fs::create_dir_all(&host_prefix).expect("host prefix");

    let sandbox_staged = stage_trainer_into_prefix_with(
        &sandbox_prefix,
        &trainer,
        &FakeHostPathProbe::default(),
        false,
    )
    .expect("sandbox staging");

    let host_staged_dir = host_prefix
        .join("drive_c")
        .join(STAGED_TRAINER_ROOT)
        .join("MyTrainer");
    fs::create_dir_all(host_staged_dir.join("stale")).expect("stale content");
    fs::write(host_staged_dir.join("stale/old.dll"), b"old").expect("stale file");
    stage_on_host_with(
        &trainer,
        &source,
        &host_staged_dir,
        std::ffi::OsStr::new("MyTrainer.exe"),
        false,
    )
    .expect("host staging");

    let sandbox_staged_dir = sandbox_prefix
        .join("drive_c")
        .join(STAGED_TRAINER_ROOT)
        .join("MyTrainer");
    let expected = snapshot(&sandbox_staged_dir);
    assert_eq!(snapshot(&host_staged_dir), expected);
    assert!(expected.contains_key("MyTrainer.exe"));
    assert!(expected.contains_key("helper.DLL"));
    assert!(expected.contains_key(".hidden.ini"));
    assert!(expected.contains_key("assets/nested/deep.bin"));
    assert!(!expected.contains_key("readme.txt"));
    assert!(!expected.keys().any(|key| key.starts_with("ignored-dir")));
    assert!(!expected
        .keys()
        .any(|key| key.starts_with("assets/linked.dll")));
    assert!(sandbox_staged.ends_with("MyTrainer.exe"));
}

#[test]
fn host_staging_failure_is_path_free() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let missing = temp_dir.path().join("missing/MyTrainer.exe");
    let error = stage_on_host_with(
        &missing,
        missing.parent().expect("parent"),
        &temp_dir.path().join("staged"),
        std::ffi::OsStr::new("MyTrainer.exe"),
        false,
    )
    .expect_err("missing trainer");
    assert_eq!(error.to_string(), "trainer staging on the host failed");
}

#[test]
fn host_staging_refuses_relative_paths_before_running_anything() {
    let error = stage_on_host_with(
        Path::new("relative/MyTrainer.exe"),
        Path::new("relative"),
        Path::new("/tmp/staged"),
        std::ffi::OsStr::new("MyTrainer.exe"),
        false,
    )
    .expect_err("relative path");
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
}
