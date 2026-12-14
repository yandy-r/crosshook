//! App-side setup for native UI tests.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Context as _, Result};
use crosshook_app::bootstrap::{
    pre_runtime_with_host, BootstrapOptions, FlatpakMigrationReport, PreRuntimeHost,
    PreRuntimeOptions,
};
use crosshook_app::instance_lock::{
    AcquireError, InstanceLock, InstanceLockAttempt, InstanceLockPaths,
};
use crosshook_app::{App, BootstrappedApp};
use tempfile::TempDir;

use super::Session;

const BENCH_ROOT: &str = "@CROSSHOOK_BENCH_ROOT@";
const PROFILES: &[(&str, &str)] = &[
    (
        "bench-game-0000.toml",
        include_str!("../../tests/fixtures/m0-01/bench-game-0000.toml"),
    ),
    (
        "bench-game-0001.toml",
        include_str!("../../tests/fixtures/m0-01/bench-game-0001.toml"),
    ),
];

/// Owns the application and its temporary stores for the lifetime of a test.
pub struct FixtureApp {
    app: BootstrappedApp,
    runtime: tokio::runtime::Runtime,
    root: TempDir,
}

impl FixtureApp {
    /// Provides the real app services and stores to a test's effect handler.
    pub fn app(&self) -> &BootstrappedApp {
        &self.app
    }

    /// Runs `work` to completion on the fixture's runtime (a direct service call in a test).
    #[cfg(test)]
    pub(crate) fn block_on<F: std::future::Future>(&self, work: F) -> F::Output {
        self.runtime.block_on(work)
    }

    /// Returns the fixture root, including the synthetic launch log.
    pub fn root(&self) -> &Path {
        self.root.path()
    }

    /// Boots a fresh app with this fixture's persisted settings and the same seed profiles.
    pub fn reopen_settings(&self) -> Result<Self> {
        let settings = fs::read(self.app.stores().settings.settings_path())?;
        fixture_app_with_settings(&settings)
    }

    /// Finishes a launch recorded by a History tab test.
    #[cfg(test)]
    pub(crate) fn finish_launch(&self, operation_id: &str, method: &str) {
        use std::os::unix::process::ExitStatusExt as _;
        use std::process::ExitStatus;

        let report =
            crosshook_core::launch::diagnostics::analyze(Some(ExitStatus::from_raw(0)), "", method);
        self.app
            .stores()
            .metadata
            .record_launch_finished(operation_id, Some(0), None, &report)
            .unwrap();
    }

    /// Adds a local indexed-profile manifest for tests of the Community wizard.
    #[cfg(test)]
    pub(crate) fn community_manifest(&self) -> Result<std::path::PathBuf> {
        use crosshook_core::community::{
            CommunityProfileManifest, CommunityProfileMetadata, CommunityTapSubscription,
        };
        use crosshook_core::profile::GameProfile;

        let tap = CommunityTapSubscription {
            url: "https://example.invalid/fixture-community.git".to_owned(),
            ..CommunityTapSubscription::default()
        };
        let stores = self.app.stores();
        let workspace = stores.community_taps.resolve_workspace(&tap)?;
        stores.settings.update(|settings| {
            settings.community_taps = vec![tap];
            Ok::<_, anyhow::Error>(())
        })??;
        let mut profile = GameProfile::default();
        profile.launch.method = "native".to_owned();
        profile
            .launch
            .custom_env_vars
            .insert("COMMUNITY_FIXTURE".into(), "source".into());
        profile
            .trainer
            .required_protontricks
            .push("vcrun2019".to_owned());
        let manifest = CommunityProfileManifest::new(
            CommunityProfileMetadata {
                game_name: "Fixture Community Game".to_owned(),
                ..CommunityProfileMetadata::default()
            },
            profile,
        );
        fs::create_dir_all(&workspace.local_path)?;
        let path = workspace.local_path.join("community-profile.json");
        let mut document = serde_json::to_value(&manifest)?;
        document["schema_version"] = manifest.schema_version.into();
        fs::write(&path, serde_json::to_vec(&document)?)?;
        Ok(path)
    }

    /// Reads an export through the test fixture's temporary folder.
    #[cfg(test)]
    pub(crate) fn exported_manifest(&self, path: &Path) -> Result<Option<serde_json::Value>> {
        anyhow::ensure!(
            path.starts_with(self.root()),
            "export test must stay in the fixture"
        );
        match fs::read(path) {
            Ok(contents) => Ok(Some(serde_json::from_slice(&contents)?)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Seeds an alpha profile and game-directory detection fixtures.
    #[cfg(test)]
    pub(crate) fn seed_mod_fixture(&self) -> Result<std::path::PathBuf> {
        let games = self.root().join("mods-fixture");
        fs::create_dir(&games)?;
        for artifact in ["game.exe", "dxgi.dll", "ReShade.ini", "skse64_loader.exe"] {
            fs::write(games.join(artifact), "")?;
        }
        let mut profile = crosshook_core::profile::GameProfile::default();
        profile.game.executable_path = games.join("game.exe").to_string_lossy().into_owned();
        profile.trainer.path = games.join("trainer.exe").to_string_lossy().into_owned();
        profile.trainer.loading_mode = crosshook_core::profile::TrainerLoadingMode::CopyToPrefix;
        let profiles = self.app().services().profiles.clone();
        self.runtime
            .block_on(profiles.save("alpha".into(), profile))?;
        Ok(games)
    }

    /// Checks that a file created by the Mods fixture remains after a registry edit.
    #[cfg(test)]
    pub(crate) fn mod_fixture_file_exists(&self, name: &str) -> bool {
        self.root().join("mods-fixture").join(name).is_file()
    }

    /// Loads the executable field of a saved fixture profile.
    #[cfg(test)]
    pub(crate) fn saved_import_values(&self, name: &str) -> Result<(String, String)> {
        let profile = self.app.stores().profiles.load(name)?;
        Ok((
            profile.game.executable_path,
            profile.trainer.community_trainer_sha256,
        ))
    }
}

impl Drop for FixtureApp {
    fn drop(&mut self) {
        let finished = self
            .runtime
            .block_on(self.app.shutdown(Duration::from_secs(2)));
        if !std::thread::panicking() {
            assert!(finished, "fixture app still has running jobs");
        }
    }
}

/// Opens fresh profile, TOML settings and SQLite stores seeded from M0-01.
/// Startup only touches the fixture roots. Each invocation owns its runtime
/// and can run alongside other tests without changing process environment.
pub fn fixture_app() -> Result<FixtureApp> {
    fixture_app_with_settings(b"offline_mode = true\n")
}

fn fixture_app_with_settings(settings: &[u8]) -> Result<FixtureApp> {
    let root = tempfile::tempdir().context("create native UI fixture root")?;
    let config_dir = root.path().join("config/crosshook");
    let data_dir = root.path().join("data/crosshook");
    let profiles = config_dir.join("profiles");
    fs::create_dir_all(&profiles)?;
    let path = root.path().to_str().context("fixture root must be UTF-8")?;
    anyhow::ensure!(
        !path.chars().any(char::is_control),
        "fixture root contains control characters"
    );
    // Escape the substituted path as TOML string content.
    let path = path.replace('\\', "\\\\").replace('"', "\\\"");
    for (name, source) in PROFILES {
        fs::write(profiles.join(name), source.replace(BENCH_ROOT, &path))?;
    }
    fs::write(config_dir.join("settings.toml"), settings)?;
    fs::write(
        root.path().join("launch.log"),
        include_str!("../../tests/fixtures/m0-01/launch.txt"),
    )?;

    let paths = InstanceLockPaths::in_dir(root.path());
    let pre = pre_runtime_with_host(PreRuntimeOptions::new(), &mut FixtureHost(paths))
        .map_err(|error| anyhow!(error.user_message()))?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let opts = BootstrapOptions::fixture(config_dir, data_dir)
        .with_runtime_handle(runtime.handle().clone());
    let (app, _) = App::bootstrap(pre, opts).map_err(|error| anyhow!(error.user_message()))?;
    anyhow::ensure!(
        app.instance().holds_lock(),
        "fixture instance lock unavailable"
    );
    anyhow::ensure!(
        app.stores().metadata.is_available(),
        "fixture metadata store unavailable"
    );
    Ok(FixtureApp { app, runtime, root })
}

/// A [`Session`] over the fixture app, for tests that drive the production
/// Library and Hero hosts (`library_host`, `hero_host`). The renderer plan is
/// the one of a Phase A that did not run (nothing renders through it here),
/// and the layout and pane preferences come from the fixture's own
/// `settings.toml`; the display and controller preferences are their defaults.
pub fn fixture_session(fixture: &FixtureApp) -> Session {
    let prefs = super::renderer_policy::read_startup_prefs_from(&fixture.app.stores().settings);
    let ui = super::renderer_policy::StartupUi {
        theme: Default::default(),
        high_contrast: Default::default(),
        reduced_motion: Default::default(),
        layout: prefs.layout,
        window_size: prefs.window_size,
        palette_recent: prefs.palette_recent,
        panes: prefs.panes,
        controller: Default::default(),
    };
    Session::new(
        fixture.app.clone(),
        fixture.runtime.handle().clone(),
        Arc::new(super::startup::missing_plan()),
        ui,
    )
}

struct FixtureHost(InstanceLockPaths);

impl PreRuntimeHost for FixtureHost {
    fn thread_count(&self) -> Option<u32> {
        None
    }

    fn acquire_instance_lock(&mut self, _: Option<Duration>) -> InstanceLockAttempt {
        match InstanceLock::try_acquire(&self.0) {
            Ok(lock) => InstanceLockAttempt::Acquired(lock),
            Err(AcquireError::Contended) => InstanceLockAttempt::Contended,
            Err(AcquireError::Unavailable(reason, _)) => {
                InstanceLockAttempt::Unavailable(reason.reason())
            }
        }
    }

    fn is_flatpak(&self) -> bool {
        false
    }

    fn host_xdg_opt_in(&self) -> bool {
        false
    }

    fn override_xdg(&mut self) {
        unreachable!("fixture is outside Flatpak")
    }

    fn run_flatpak_migration(&mut self) -> std::result::Result<FlatpakMigrationReport, String> {
        unreachable!("fixture does not migrate host files")
    }

    fn migrate_legacy_app_id(&mut self) {}

    fn env_var(&self, _: &OsStr) -> Option<OsString> {
        None
    }

    fn set_env_var(&mut self, _: &OsStr, _: &OsStr) {
        unreachable!("fixture has no environment policy")
    }

    fn remove_env_var(&mut self, _: &OsStr) {
        unreachable!("fixture has no environment policy")
    }
}
