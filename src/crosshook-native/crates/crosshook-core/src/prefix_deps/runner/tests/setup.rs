//! YAN-3203: an explicit repair sets a Proton prefix up with another build
//! (`proton run wineboot -u`) before the restore.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tempfile::{tempdir, TempDir};

use super::{make_fake_binary, pin_path_sh};
use crate::prefix_deps::runner::bounded::{Limits, DRAIN_GRACE};
use crate::prefix_deps::runner::setup::setup_prefix_with_limits;
use crate::prefix_deps::runner::{repair_sets_up_prefix, ProtonBuild, ProtonBuildSource};

/// A compat-data root with a `pfx`, and a fake build "GE-Proton11-15" whose
/// launcher runs `body` after recording `"$*" STEAM_COMPAT_DATA_PATH`.
struct Fixture {
    _dir: TempDir,
    root: PathBuf,
    build: PathBuf,
    launcher: String,
}

impl Fixture {
    fn new(body: &str) -> Self {
        let dir = tempdir().unwrap();
        let root = dir.path().join("compatdata");
        fs::create_dir_all(root.join("pfx")).unwrap();
        let build = dir.path().join("GE-Proton11-15");
        let bin = build.join("files/bin");
        fs::create_dir_all(&bin).unwrap();
        make_fake_binary(&bin, "wine", "#!/bin/sh\nexit 0\n");
        make_fake_binary(&bin, "wineserver", "#!/bin/sh\nexit 0\n");
        let launcher = make_fake_binary(
            &build,
            "proton",
            &format!(
                "#!/bin/sh\n{}\nprintf '%s %s\\n' \"$*\" \"$STEAM_COMPAT_DATA_PATH\" >> \"$(dirname \"$0\")/calls\"\n{body}\n",
                pin_path_sh()
            ),
        );
        Self {
            _dir: dir,
            root,
            build,
            launcher,
        }
    }

    fn pfx(&self) -> String {
        self.root.join("pfx").to_string_lossy().into_owned()
    }

    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.build.join("calls"))
            .map(|text| text.lines().map(str::to_string).collect())
            .unwrap_or_default()
    }

    async fn setup(&self, prefix: &str, proton: &str) -> Result<(), String> {
        setup_prefix_with_limits(prefix, proton, limits(Duration::from_secs(10)), false).await
    }
}

/// What Proton's `run` does to `config_info`: records the running build.
const RECORD_BUILD: &str = "printf '11.0-100\\n%s/files/share/fonts/\\n' \"$(cd \"$(dirname \"$0\")\" && pwd)\" > \"$STEAM_COMPAT_DATA_PATH/config_info\"";

fn limits(timeout: Duration) -> Limits {
    Limits {
        timeout,
        drain_grace: DRAIN_GRACE,
    }
}

#[tokio::test]
async fn setup_runs_wineboot_through_the_build_and_checks_the_recorded_build() {
    let f = Fixture::new(RECORD_BUILD);

    f.setup(&f.pfx(), &f.launcher).await.unwrap();
    // The build directory works as well as its launcher.
    f.setup(f.root.to_str().unwrap(), f.build.to_str().unwrap())
        .await
        .unwrap();

    let call = format!("run wineboot -u {}", f.root.display());
    assert_eq!(f.calls(), vec![call.clone(), call]);
}

#[tokio::test]
async fn a_failed_setup_names_the_build_and_wine_error() {
    let f = Fixture::new(
        "echo 'HTTP/1.1 200 OK' >&2\necho 'wine: could not load kernel32.dll, status c0000135' >&2\nexit 1",
    );

    let error = f.setup(&f.pfx(), &f.launcher).await.unwrap_err();

    assert_eq!(
        error,
        "setting up the prefix with Proton build “GE-Proton11-15” failed (exit code Some(1)): \
         wine: could not load kernel32.dll, status c0000135"
    );
}

#[tokio::test]
async fn a_setup_that_records_no_build_fails() {
    let f = Fixture::new("exit 0");

    let error = f.setup(&f.pfx(), &f.launcher).await.unwrap_err();

    assert!(error.contains("does not record this build"), "{error}");
}

#[tokio::test]
async fn a_hung_setup_times_out() {
    let f = Fixture::new("sleep 30");

    let error = setup_prefix_with_limits(
        &f.pfx(),
        &f.launcher,
        limits(Duration::from_millis(200)),
        false,
    )
    .await
    .unwrap_err();

    assert!(error.contains("timed out"), "{error}");
}

#[tokio::test]
async fn setup_refuses_a_missing_launcher_or_a_non_compat_data_prefix() {
    let f = Fixture::new(RECORD_BUILD);
    let missing = f.build.join("missing/proton");
    let error = f
        .setup(&f.pfx(), missing.to_str().unwrap())
        .await
        .unwrap_err();
    assert!(error.contains("has no proton launcher"), "{error}");

    let plain = f.root.parent().unwrap().join("plain-prefix");
    fs::create_dir_all(&plain).unwrap();
    let error = f
        .setup(plain.to_str().unwrap(), &f.launcher)
        .await
        .unwrap_err();
    assert!(error.contains("not a Proton compat-data prefix"), "{error}");
    assert!(f.calls().is_empty(), "Proton ran");
}

fn build(source: ProtonBuildSource, usable: bool) -> ProtonBuild {
    ProtonBuild {
        path: "/opt/GE-Proton11-15/proton".to_string(),
        source,
        usable,
    }
}

#[test]
fn only_another_usable_build_on_a_proton_prefix_sets_it_up() {
    let f = Fixture::new("exit 0");
    let pfx = PathBuf::from(f.pfx());
    let other = |source| repair_sets_up_prefix(&pfx, &build(source, true));

    // No `config_info`: not a prefix Proton set up.
    assert!(!other(ProtonBuildSource::RequestingProfile));

    fs::write(
        f.root.join("config_info"),
        "11.0-100\n/gone/Proton/files/share/fonts/\n",
    )
    .unwrap();
    assert!(other(ProtonBuildSource::RequestingProfile));
    assert!(other(ProtonBuildSource::Profile));
    assert!(!other(ProtonBuildSource::PrefixBuild));
    assert!(!repair_sets_up_prefix(
        Path::new(&f.pfx()),
        &build(ProtonBuildSource::RequestingProfile, false)
    ));

    // The prefix's build still shows but cannot run (half removed, or its
    // drive went away): never replaced.
    fs::write(
        f.root.join("config_info"),
        format!("11.0-100\n{}/files/share/fonts/\n", f.build.display()),
    )
    .unwrap();
    fs::remove_dir_all(f.build.join("files/bin")).unwrap();
    assert!(!other(ProtonBuildSource::RequestingProfile));
}

#[tokio::test]
async fn a_setup_that_records_another_build_fails() {
    let f = Fixture::new(
        "printf '11.0-100\\n/elsewhere/Proton/files/share/fonts/\\n' > \"$STEAM_COMPAT_DATA_PATH/config_info\"",
    );

    let error = f.setup(&f.pfx(), &f.launcher).await.unwrap_err();

    assert!(error.contains("does not record this build"), "{error}");
}
