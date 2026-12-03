//! The Optimizations section save against the real `ProfileWriter`: every
//! shipped catalog option written through the native path, the predicted
//! revision, byte parity with Classic's `profile_save_launch_optimizations`,
//! a refused id, and the preset actions.

use crosshook_app::services::profiles::LaunchOptimizationsPayload;
use crosshook_view_model::launch::options::OptimizationsRecord;

use super::*;

fn job(record: OptimizationsRecord, expected: Option<RevisionHash>) -> OptimizationsSaveJob {
    RecordSaveJob {
        origin: crosshook_app::WriteOrigin::new(1, 1),
        name: GAME.to_owned(),
        record,
        expected,
        keep_mine: false,
    }
}

#[test]
fn every_shipped_option_saves_through_the_native_path() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let catalog = wait(port.optimization_catalog()).expect("catalog");
    assert!(!catalog.is_empty());
    for entry in &catalog {
        let load = wait(port.load_optimizations(GAME.to_owned())).expect("load");
        assert_eq!(
            load.revision,
            optimizations_revision(&load.base, &load.record)
        );
        let record = load.record.with_enabled(vec![entry.id.clone()]);
        let predicted = optimizations_revision(&load.base, &record);
        let outcome = wait(port.save_optimizations(job(record, Some(load.revision))));
        let OptimizationsSaveOutcome::Committed { loaded, revision } = outcome else {
            panic!("{} saved: {outcome:?}", entry.id);
        };
        assert_eq!(revision, predicted, "{} revision is predicted", entry.id);
        assert_eq!(
            loaded.record.enabled_option_ids,
            std::slice::from_ref(&entry.id)
        );
        let disk = on_disk(&fixture, GAME);
        assert_eq!(
            disk.launch.optimizations.enabled_option_ids,
            std::slice::from_ref(&entry.id),
            "{} is on disk",
            entry.id
        );
    }
}

#[test]
fn an_optimizations_save_is_byte_identical_to_classic() {
    let fixture = fixture_app().expect("fixture app");
    let seed = std::fs::read(profile_path(&fixture, GAME)).expect("seed");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let id = wait(port.optimization_catalog()).expect("catalog")[0]
        .id
        .clone();
    let load = wait(port.load_optimizations(GAME.to_owned())).expect("load");
    let record = load.record.with_enabled(vec![id.clone()]);
    let outcome = wait(port.save_optimizations(job(record, Some(load.revision))));
    assert!(
        matches!(outcome, OptimizationsSaveOutcome::Committed { .. }),
        "{outcome:?}"
    );
    let native = std::fs::read(profile_path(&fixture, GAME)).expect("native bytes");

    // Classic: `profile_save_launch_optimizations(name, { enabled_option_ids })`.
    std::fs::write(profile_path(&fixture, GAME), &seed).expect("restore seed");
    let writer = fixture.app().services().profiles.clone();
    let payload = LaunchOptimizationsPayload {
        enabled_option_ids: vec![id],
        switch_active_preset: None,
    };
    run_on_app(&fixture, async move {
        writer
            .save_launch_optimizations(GAME.to_owned(), payload)
            .await
    })
    .expect("classic save");
    let classic = std::fs::read(profile_path(&fixture, GAME)).expect("classic bytes");
    assert_eq!(native, classic, "the native save writes Classic's bytes");
}

#[test]
fn an_unknown_option_id_fails_without_writing() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let load = wait(port.load_optimizations(GAME.to_owned())).expect("load");
    let before = toml_text(&fixture, GAME);
    let record = load
        .record
        .with_enabled(vec!["not-a-real-option".to_owned()]);
    let outcome = wait(port.save_optimizations(job(record, Some(load.revision))));
    assert!(
        matches!(outcome, OptimizationsSaveOutcome::Failed(_)),
        "{outcome:?}"
    );
    assert_eq!(toml_text(&fixture, GAME), before, "nothing was written");
}

#[test]
fn preset_actions_rewrite_the_section_and_activate_the_preset() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let id = wait(port.optimization_catalog()).expect("catalog")[0]
        .id
        .clone();
    let manual = wait(port.optimization_preset(OptimizationPresetAction::Manual {
        name: GAME.to_owned(),
        preset_name: "Mine".to_owned(),
        enabled_option_ids: vec![id.clone()],
    }))
    .expect("manual preset");
    assert_eq!(manual.record.active_preset, "Mine");
    assert_eq!(manual.record.presets["Mine"], std::slice::from_ref(&id));
    assert_eq!(manual.record.enabled_option_ids, std::slice::from_ref(&id));

    let bundled = wait(port.bundled_optimization_presets()).expect("bundled presets");
    let preset = bundled.first().expect("a bundled preset").clone();
    let applied = wait(port.optimization_preset(OptimizationPresetAction::Bundled {
        name: GAME.to_owned(),
        preset_id: preset.preset_id.clone(),
    }))
    .expect("bundled preset");
    let key = format!("bundled/{}", preset.preset_id);
    assert_eq!(applied.record.active_preset, key);
    assert_eq!(applied.record.enabled_option_ids, preset.enabled_option_ids);

    let back = wait(port.optimization_preset(OptimizationPresetAction::Saved {
        name: GAME.to_owned(),
        key: "Mine".to_owned(),
    }))
    .expect("switch back");
    assert_eq!(back.record.active_preset, "Mine");
    assert_eq!(back.record.enabled_option_ids, [id]);
    let disk = on_disk(&fixture, GAME);
    assert_eq!(disk.launch.active_preset, "Mine");
}
