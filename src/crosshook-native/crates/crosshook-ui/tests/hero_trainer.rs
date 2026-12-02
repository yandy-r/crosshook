//! Hero Trainer tab (M2-10) against the real application services on
//! fixture stores: a trainer autosave writes TOML byte-identical to
//! Classic's save path for the same edits.
//!
//! Classic's path is the Tauri `profile_save` the trainer autosave calls:
//! `profile_load` (no collection layer, `clear_extra`,
//! `normalizeProfileForEdit`), the user's injection edits, then
//! `ProfileWriter::save`. The native path is `AppTrainer::save`, which
//! applies the `TrainerDraft` onto the loaded base and calls the same
//! writer, so the two files must match byte for byte.

// Test driver: fixture files and waiting on the app runtime from test
// threads, never a UI thread.
#![allow(clippy::disallowed_methods)]

use std::fs;
use std::time::{Duration, Instant};

use crosshook_core::profile::GameProfile;
use crosshook_ui::bridge::{
    trainer_test_load, AppTrainer, LocalFuture, TrainerPort, TrainerSaveJob, TrainerSaveOutcome,
};
use crosshook_ui::testing::{fixture_app, FixtureApp};
use crosshook_view_model::hero::{InjectionMethod, LoadedDllHook};

const NAME: &str = "bench-game-0000";

fn profile_path(fixture: &FixtureApp) -> std::path::PathBuf {
    fixture
        .root()
        .join("config/crosshook/profiles")
        .join(format!("{NAME}.toml"))
}

fn block_on_local<T>(future: LocalFuture<T>) -> T {
    let mut future = future;
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let std::task::Poll::Ready(value) = std::future::Future::poll(future.as_mut(), &mut cx) {
            return value;
        }
        assert!(Instant::now() < deadline, "local future did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn block_on<T: Send + 'static>(
    fixture: &FixtureApp,
    work: impl std::future::Future<Output = T> + Send + 'static,
) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    drop(fixture.app().spawn(async move {
        let _ = tx.send(work.await);
    }));
    rx.recv_timeout(Duration::from_secs(10))
        .expect("app work finished")
}

/// Classic's trainer save: load for edit, apply the injection edits the
/// user made, save through `ProfileWriter`.
fn classic_save(fixture: &FixtureApp, edit: impl FnOnce(&mut GameProfile)) {
    let app = fixture.app().clone();
    let mut profile = block_on(fixture, async move {
        let services = app.services();
        let profile = services.profiles.load(NAME.to_owned()).await?;
        let mut profile = services.collections.apply_defaults(profile, None).await?;
        profile.clear_extra();
        Ok::<_, crosshook_app::AppError>(crosshook_core::profile::normalize_profile_for_edit(
            profile,
        ))
    })
    .unwrap();
    edit(&mut profile);
    let app = fixture.app().clone();
    block_on(fixture, async move {
        app.services().profiles.save(NAME.to_owned(), profile).await
    })
    .unwrap();
}

#[test]
fn trainer_autosave_is_byte_identical_to_classic() {
    let fixture = fixture_app().unwrap();
    let seed = fs::read(profile_path(&fixture)).unwrap();
    let port = AppTrainer::for_fixture(&fixture);
    let load = block_on_local(port.load(NAME.to_owned())).unwrap();
    let mut draft = load.draft.clone();
    draft.trainer_path = "/trainers/quest/trainer.exe".into();
    draft.injection.method = InjectionMethod::LoadLibrary;
    draft.injection.timeout_ms = 2500;
    draft.injection.loaded_hooks = vec![LoadedDllHook {
        id: "dll-1".into(),
        name: "Overlay bootstrap".into(),
        path: "/hooks/overlay.dll".into(),
        enabled: true,
    }];
    let outcome = block_on_local(port.save(TrainerSaveJob {
        origin: crosshook_app::WriteOrigin::new(1, 1),
        name: NAME.to_owned(),
        base: load.base,
        draft: draft.clone(),
        expected: Some(load.revision),
        keep_mine: false,
    }));
    assert!(
        matches!(outcome, TrainerSaveOutcome::Committed { .. }),
        "trainer save committed: {outcome:?}"
    );
    let native_bytes = fs::read(profile_path(&fixture)).unwrap();

    // Restore the seed and save the same edits through Classic's path.
    fs::write(profile_path(&fixture), &seed).unwrap();
    classic_save(&fixture, |profile| {
        profile.trainer.path = "/trainers/quest/trainer.exe".into();
        profile.injection.method = crosshook_core::profile::InjectionMethod::LoadLibrary;
        profile.injection.timeout_ms = 2500;
        profile.injection.loaded_hooks = vec![crosshook_core::profile::LoadedDllHook {
            id: "dll-1".into(),
            name: "Overlay bootstrap".into(),
            path: "/hooks/overlay.dll".into(),
            enabled: true,
            extra: Default::default(),
        }];
        profile.injection.dll_paths = vec!["/hooks/overlay.dll".into()];
        profile.injection.inject_on_launch = vec![true];
    });
    let classic_bytes = fs::read(profile_path(&fixture)).unwrap();
    assert_eq!(
        native_bytes, classic_bytes,
        "native trainer TOML must equal Classic's for the same edits"
    );
    // A stale expected revision is refused, never overwritten.
    let load = block_on_local(port.load(NAME.to_owned())).unwrap();
    let outcome = block_on_local(port.save(TrainerSaveJob {
        origin: crosshook_app::WriteOrigin::new(1, 1),
        name: NAME.to_owned(),
        base: load.base,
        draft,
        expected: Some(crosshook_view_model::profile::autosave::RevisionHash::new(
            "stale".to_owned(),
        )),
        keep_mine: false,
    }));
    assert!(matches!(outcome, TrainerSaveOutcome::ChangedOnDisk { .. }));
    let _ = trainer_test_load(crosshook_view_model::hero::TrainerDraft::default());
}
