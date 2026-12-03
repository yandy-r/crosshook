//! The production collections port against the fixture app's real services.

use super::*;

/// Polls a port future while the fixture app's runtime does the work.
#[allow(clippy::disallowed_methods)] // test driver waits for the app runtime, never a UI thread
fn wait<T>(future: LocalFuture<T>) -> T {
    use std::task::{Context, Poll, Waker};
    use std::time::{Duration, Instant};
    let mut future = future;
    let mut cx = Context::from_waker(Waker::noop());
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Poll::Ready(value) = std::future::Future::poll(future.as_mut(), &mut cx) {
            return value;
        }
        assert!(Instant::now() < deadline, "port future did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The production port against the real collections service on the fixture stores:
/// create, add, read back the membership, remove.
#[test]
fn the_production_port_creates_and_toggles_memberships() {
    let fixture = super::super::fixture::fixture_app().expect("fixture app");
    let port = AppCollections::for_fixture(&fixture);
    let profile = "bench-game-0000".to_owned();
    assert!(port.available());

    let id = wait(port.create("  RPGs ".to_owned())).expect("create");
    let (all, member_of) = wait(port.assignment(profile.clone())).expect("read");
    assert_eq!(
        all,
        [CollectionSummary {
            id: id.clone(),
            name: "RPGs".into()
        }]
    );
    assert!(member_of.is_empty());

    wait(port.set_member(id.clone(), profile.clone(), true)).expect("add");
    let (_, member_of) = wait(port.assignment(profile.clone())).expect("read");
    assert_eq!(member_of, std::slice::from_ref(&id));

    wait(port.set_member(id, profile.clone(), false)).expect("remove");
    let (_, member_of) = wait(port.assignment(profile)).expect("read");
    assert!(member_of.is_empty());
}

/// The defaults editor round-trips through the store, and a member's effective launch
/// settings are exactly `apply_collection_defaults` of its profile (YAN-800 acceptance).
#[test]
fn defaults_round_trip_and_effective_values_equal_the_merge() {
    use crosshook_app::services::collections::CollectionsService;
    use crosshook_core::profile::{CollectionDefaultsSection, GamescopeConfig};

    let fixture = super::super::fixture::fixture_app().expect("fixture app");
    let port = AppCollections::for_fixture(&fixture);
    let profile = "bench-game-0000".to_owned();
    let id = wait(port.create("Tuned".to_owned())).expect("create");
    let metadata = fixture.app().stores().metadata.clone();
    // A field the editor does not show must survive its save.
    let seeded = CollectionDefaultsSection {
        gamescope: Some(GamescopeConfig::default()),
        ..CollectionDefaultsSection::default()
    };
    metadata
        .set_collection_defaults(&id, Some(&seeded))
        .expect("seed");

    let edit = DefaultsEdit {
        method: Some("proton_run".to_owned()),
        network_isolation: Some(true),
        env: vec![("CROSSHOOK_TEST".to_owned(), "1".to_owned())],
    };
    wait(port.save_defaults(id.clone(), edit.clone())).expect("save");
    let read = wait(port.defaults(id.clone())).expect("read");
    assert_eq!(read.method, edit.method);
    assert_eq!(read.network_isolation, edit.network_isolation);
    assert_eq!(read.env, edit.env);
    assert_eq!(read.other_overrides, ["gamescope"]);

    let effective = wait(port.effective(id.clone(), profile.clone())).expect("effective");
    let stored = metadata.get_collection_defaults(&id).expect("stored");
    assert!(
        stored.as_ref().is_some_and(|d| d.gamescope.is_some()),
        "gamescope kept"
    );
    let raw = fixture
        .app()
        .stores()
        .profiles
        .load(&profile)
        .expect("profile");
    let merged = CollectionsService::resolve(raw, stored.as_ref());
    assert_eq!(
        effective,
        super::super::collection_defaults::effective_launch(&merged)
    );
    assert_eq!(effective.method, "proton_run");
    assert!(effective.network_isolation);
    assert!(effective
        .env
        .contains(&("CROSSHOOK_TEST".to_owned(), "1".to_owned())));
}

/// The native export of a fixture collection is byte-for-byte the checked-in golden file,
/// which the Classic `collection_export_to_toml` path also writes (same core renderer;
/// `crosshook-app`'s `export_file` tests compare the two paths directly).
/// `CROSSHOOK_BLESS=1` rewrites the golden file.
#[test]
#[allow(clippy::disallowed_methods)] // a test thread reads the exported files, never a UI thread
fn the_native_export_matches_the_classic_golden_file() {
    use crosshook_core::profile::CollectionDefaultsSection;

    const GOLDEN: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/collections/fixture-picks.crosshook-collection.toml"
    );
    let fixture = super::super::fixture::fixture_app().expect("fixture app");
    let port = AppCollections::for_fixture(&fixture);
    let id = wait(port.create("Fixture Picks".to_owned())).expect("create");
    wait(port.set_description(id.clone(), Some("Two bench games".to_owned())))
        .expect("description");
    for profile in ["bench-game-0000", "bench-game-0001"] {
        wait(port.set_member(id.clone(), profile.to_owned(), true)).expect("add");
    }
    let mut defaults = CollectionDefaultsSection {
        method: Some("proton_run".to_owned()),
        network_isolation: Some(false),
        ..CollectionDefaultsSection::default()
    };
    defaults
        .custom_env_vars
        .insert("DXVK_HUD".to_owned(), "fps".to_owned());
    fixture
        .app()
        .stores()
        .metadata
        .set_collection_defaults(&id, Some(&defaults))
        .expect("defaults");

    // The Classic command path (`collection_export_to_toml`) writes the same golden bytes.
    let classic = fixture.root().join("classic.crosshook-collection.toml");
    let service = fixture.app().services().collections.clone();
    let classic_path = classic.to_string_lossy().into_owned();
    let classic_id = id.clone();
    wait(port.run(async move { service.export_to_toml(classic_id, classic_path).await }))
        .expect("classic export");

    let out = fixture.root().join("export.crosshook-collection.toml");
    let written = wait(port.export(id, out.clone(), SaveMode::CreateNew)).expect("export");
    assert_eq!(written, out);
    let bytes = std::fs::read_to_string(&out).expect("exported file");
    if std::env::var_os("CROSSHOOK_BLESS").is_some() {
        std::fs::write(GOLDEN, &bytes).expect("bless the golden file");
    }
    let golden = std::fs::read_to_string(GOLDEN).expect("golden file");
    assert_eq!(bytes, golden, "native export");
    assert_eq!(
        std::fs::read_to_string(&classic).expect("classic file"),
        golden,
        "Classic export"
    );
}

/// Import through the production port: the golden preset previews against the fixture
/// profiles with every default listed, and Import applies the reviewed preview even after the
/// file changes on disk.
#[test]
#[allow(clippy::disallowed_methods)] // a test thread writes the preset files, never a UI thread
fn import_applies_the_reviewed_preview_not_the_file_on_disk() {
    let fixture = super::super::fixture::fixture_app().expect("fixture app");
    let port = AppCollections::for_fixture(&fixture);
    let path = fixture.root().join("picks.crosshook-collection.toml");
    let golden =
        include_str!("../../../tests/fixtures/collections/fixture-picks.crosshook-collection.toml");
    std::fs::write(&path, golden).expect("write the preset");

    let review = wait(port.preview_import(path.clone())).expect("preview");
    assert_eq!(review.name, "Fixture Picks");
    let matched: Vec<&str> = review
        .matched
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(matched, ["bench-game-0000", "bench-game-0001"]);
    assert!(review.ambiguous.is_empty() && review.unmatched.is_empty());
    assert_eq!(
        review.defaults,
        [
            "method = \"proton_run\"",
            "custom_env_vars.DXVK_HUD = \"fps\"",
            "network_isolation = false",
        ]
    );
    assert!(
        wait(port.list()).expect("list").is_empty(),
        "a preview writes nothing"
    );

    // The file changes after the review: Import still writes what was reviewed.
    std::fs::write(&path, golden.replace("proton_run", "native")).expect("rewrite");
    let id = wait(port.apply_import("Imported Picks".into(), None, Vec::new())).expect("apply");
    let defaults = wait(port.defaults(id.clone())).expect("defaults");
    assert_eq!(defaults.method.as_deref(), Some("proton_run"));
    let mut members = wait(port.members(id)).expect("members");
    members.sort();
    assert_eq!(members, ["bench-game-0000", "bench-game-0001"]);

    // The preview is used once.
    let again = wait(port.apply_import("Again".into(), None, Vec::new()));
    assert!(again.is_err(), "nothing left to import");
}
