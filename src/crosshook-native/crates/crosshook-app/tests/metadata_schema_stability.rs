//! The metadata schema stays unchanged when the native shell and Classic take
//! turns on one data directory (YAN-905). Both shells open `metadata.db`
//! through `App::bootstrap`: the native UI with `BootstrapOptions::fixture`'s
//! explicit roots, Classic with the production options. Neither opening nor a
//! profile save moves `PRAGMA user_version` or any table, index or trigger
//! definition, so a shell switch never runs a migration the other did not.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::time::Duration;

use crosshook_app::bootstrap::{
    pre_runtime_with_host, BootstrapOptions, FlatpakMigrationReport, InstanceBus, LoggingMode,
    PreRuntime, PreRuntimeHost, PreRuntimeOptions, PrefixJournalRecovery, StoreRoots, UmuRefresh,
};
use crosshook_app::instance_lock::InstanceLockAttempt;
use crosshook_app::App;
use crosshook_core::profile::GameProfile;
use tempfile::tempdir;

/// A native (non-Flatpak) Phase-A host with no environment and no lock.
struct NativeHost;

impl PreRuntimeHost for NativeHost {
    fn thread_count(&self) -> Option<u32> {
        Some(1)
    }

    fn acquire_instance_lock(&mut self, _wait: Option<Duration>) -> InstanceLockAttempt {
        InstanceLockAttempt::Unavailable("test host")
    }

    fn is_flatpak(&self) -> bool {
        false
    }

    fn host_xdg_opt_in(&self) -> bool {
        false
    }

    fn override_xdg(&mut self) {}

    fn run_flatpak_migration(&mut self) -> Result<FlatpakMigrationReport, String> {
        unreachable!("not in Flatpak")
    }

    fn migrate_legacy_app_id(&mut self) {}

    fn env_var(&self, _key: &OsStr) -> Option<OsString> {
        None
    }

    fn set_env_var(&mut self, _key: &OsStr, _value: &OsStr) {}

    fn remove_env_var(&mut self, _key: &OsStr) {}
}

fn pre_runtime() -> PreRuntime {
    pre_runtime_with_host(PreRuntimeOptions::new(), &mut NativeHost).expect("Phase A")
}

/// The native UI's options (`crosshook-ui`'s fixture uses the same call).
fn native_options(dir: &Path) -> BootstrapOptions {
    BootstrapOptions::fixture(dir.join("config"), dir.join("data"))
        .with_runtime_handle(tokio::runtime::Handle::current())
        .with_umu_refresh(UmuRefresh::Skip { reason: "test" })
        .with_prefix_journal_recovery(PrefixJournalRecovery::Skip { reason: "test" })
}

/// Classic's production options over the same explicit roots.
fn classic_options(dir: &Path) -> BootstrapOptions {
    BootstrapOptions::new()
        .with_runtime_handle(tokio::runtime::Handle::current())
        .with_store_roots(StoreRoots::Explicit {
            config_dir: dir.join("config"),
            data_dir: dir.join("data"),
        })
        .with_logging(LoggingMode::Skip)
        .with_umu_refresh(UmuRefresh::Skip { reason: "test" })
        .with_prefix_journal_recovery(PrefixJournalRecovery::Skip { reason: "test" })
        .with_instance_bus(InstanceBus::Skip { reason: "test" })
}

/// `user_version` and every schema object's SQL, sorted.
fn schema(dir: &Path) -> (i64, Vec<(String, String, Option<String>)>) {
    let conn = rusqlite::Connection::open(dir.join("data").join("metadata.db")).expect("open");
    let version = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("user_version");
    let mut statement = conn
        .prepare("SELECT type, name, sql FROM sqlite_master ORDER BY type, name")
        .expect("prepare");
    let objects = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .expect("query")
        .collect::<Result<Vec<_>, _>>()
        .expect("rows");
    (version, objects)
}

/// Bootstraps, saves one profile through the shared `ProfileWriter` (which
/// records metadata) and shuts the app down.
async fn open_and_save(options: BootstrapOptions, name: &str) {
    let (app, _report) = App::bootstrap(pre_runtime(), options).expect("bootstrap");
    assert!(
        app.stores().metadata.is_available(),
        "metadata store opened"
    );
    app.services()
        .profiles
        .save(name.to_owned(), GameProfile::default())
        .await
        .expect("profile save");
    app.shutdown(Duration::from_secs(5)).await;
}

#[tokio::test]
async fn native_and_classic_bootstraps_keep_the_metadata_schema() {
    let dir = tempdir().expect("tempdir");

    open_and_save(native_options(dir.path()), "native-first").await;
    let (version, objects) = schema(dir.path());
    assert!(
        version > 0,
        "the native bootstrap migrated the new database"
    );
    assert!(
        objects.iter().any(|(kind, ..)| kind == "table"),
        "the schema has tables"
    );

    open_and_save(classic_options(dir.path()), "classic-second").await;
    assert_eq!(
        schema(dir.path()),
        (version, objects.clone()),
        "Classic reopens the native database unchanged"
    );

    open_and_save(native_options(dir.path()), "native-third").await;
    assert_eq!(
        schema(dir.path()),
        (version, objects),
        "the native shell reopens Classic's database unchanged"
    );
}
