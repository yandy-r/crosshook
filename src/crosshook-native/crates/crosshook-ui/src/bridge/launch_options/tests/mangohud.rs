//! The MangoHud section save against the real `ProfileWriter`: every shipped
//! preset written through the native path and read back, the predicted
//! revision, byte parity with Classic's `profile_save_mangohud_config`, and
//! the section's unknown keys kept.

use crosshook_core::launch::mangohud_presets::global_mangohud_presets;
use crosshook_view_model::launch::options::{
    MangoHudPosition, MangoHudPreset, MangoHudRecord, MangoHudStat,
};

use super::*;

fn job(record: MangoHudRecord, expected: Option<RevisionHash>) -> MangoHudSaveJob {
    RecordSaveJob {
        origin: crosshook_app::WriteOrigin::new(1, 1),
        name: GAME.to_owned(),
        record,
        expected,
        keep_mine: false,
    }
}

/// Saves `record` through the port onto the profile as loaded now.
fn save(port: &AppLaunchOptions, record: impl Fn(&MangoHudRecord) -> MangoHudRecord) {
    let load = wait(port.load_mangohud(GAME.to_owned())).expect("load");
    let next = record(&load.record);
    let predicted = mangohud_revision(&load.base, &next);
    let outcome = wait(port.save_mangohud(job(next.clone(), Some(load.revision))));
    let MangoHudSaveOutcome::Committed { loaded, revision } = outcome else {
        panic!("saved: {outcome:?}");
    };
    assert_eq!(revision, predicted, "the revision is predicted");
    assert_eq!(
        loaded.record, next,
        "the re-read record is what was written"
    );
}

#[test]
fn the_presets_are_the_shipped_catalog() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let presets = wait(port.mangohud_presets()).expect("presets");
    let shipped: Vec<MangoHudPreset> = global_mangohud_presets()
        .preset
        .iter()
        .cloned()
        .map(Into::into)
        .collect();
    assert!(!presets.is_empty());
    assert_eq!(presets, shipped);
}

#[test]
fn every_shipped_preset_saves_through_the_native_path_and_reloads_equal() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let presets = wait(port.mangohud_presets()).expect("presets");
    for preset in &presets {
        save(&port, |record| MangoHudRecord {
            enabled: true,
            ..record.with_preset(preset)
        });
        let reloaded = wait(port.load_mangohud(GAME.to_owned())).expect("reload");
        assert_eq!(
            reloaded
                .record
                .active_preset(&presets)
                .map(|p| p.id.as_str()),
            Some(preset.id.as_str()),
            "{} is detected after the round trip",
            preset.id
        );
        let disk = on_disk(&fixture, GAME).launch.mangohud;
        assert!(disk.enabled);
        assert_eq!(disk.fps_limit, preset.fps_limit, "{}", preset.id);
        assert_eq!(MangoHudRecord::from(&disk), reloaded.record);
    }
}

#[test]
fn every_field_saves_and_reloads() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    for position in MangoHudPosition::ALL {
        save(&port, |record| MangoHudRecord {
            position: Some(position),
            fps_limit: Some(90),
            ..record.clone()
        });
        assert_eq!(
            on_disk(&fixture, GAME).launch.mangohud.position,
            Some(position.into())
        );
    }
    for stat in MangoHudStat::ALL {
        save(&port, |record| {
            record.with_stat(stat, !record.stats.get(stat))
        });
    }
    save(&port, |record| MangoHudRecord {
        position: None,
        fps_limit: None,
        ..record.clone()
    });
    let disk = on_disk(&fixture, GAME).launch.mangohud;
    assert_eq!((disk.position, disk.fps_limit), (None, None));
}

#[test]
fn a_mangohud_save_is_byte_identical_to_classic() {
    let fixture = fixture_app().expect("fixture app");
    let seed = std::fs::read(profile_path(&fixture, GAME)).expect("seed");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let load = wait(port.load_mangohud(GAME.to_owned())).expect("load");
    let record = MangoHudRecord {
        enabled: true,
        fps_limit: Some(60),
        position: Some(MangoHudPosition::BottomCenter),
        ..load.record.with_stat(MangoHudStat::Gpu, true)
    };
    let outcome = wait(port.save_mangohud(job(record.clone(), Some(load.revision))));
    assert!(
        matches!(outcome, MangoHudSaveOutcome::Committed { .. }),
        "{outcome:?}"
    );
    let native = std::fs::read(profile_path(&fixture, GAME)).expect("native bytes");

    // Classic: `profile_save_mangohud_config(name, profile.launch.mangohud)`.
    std::fs::write(profile_path(&fixture, GAME), &seed).expect("restore seed");
    let mut config = on_disk(&fixture, GAME).launch.mangohud;
    record.apply_to(&mut config);
    let writer = fixture.app().services().profiles.clone();
    run_on_app(&fixture, async move {
        writer.save_mangohud_config(GAME.to_owned(), config).await
    })
    .expect("classic save");
    let classic = std::fs::read(profile_path(&fixture, GAME)).expect("classic bytes");
    assert_eq!(
        String::from_utf8_lossy(&native),
        String::from_utf8_lossy(&classic),
        "the native MangoHud save writes Classic's bytes"
    );
}

#[test]
fn unknown_mangohud_keys_survive_a_save() {
    let fixture = fixture_app().expect("fixture app");
    // The fixture has no `[launch.mangohud]` table: append one with a key
    // MangoHudConfig does not know.
    let mut text = toml_text(&fixture, GAME);
    assert!(!text.contains("[launch.mangohud]"));
    text.push_str("\n[launch.mangohud]\nenabled = false\ncustom_key = \"kept\"\n");
    std::fs::write(profile_path(&fixture, GAME), text).expect("seed an unknown key");
    assert!(toml_text(&fixture, GAME).contains("custom_key"));

    let port = AppLaunchOptions::for_fixture(&fixture);
    save(&port, |record| MangoHudRecord {
        enabled: true,
        ..record.with_stat(MangoHudStat::Frametime, true)
    });
    let disk = on_disk(&fixture, GAME).launch.mangohud;
    assert!(disk.enabled && disk.frametime);
    assert!(toml_text(&fixture, GAME).contains("custom_key = \"kept\""));
    assert_eq!(
        disk.extra
            .get("custom_key")
            .and_then(|value| value.as_str()),
        Some("kept"),
        "the unknown key is still on disk"
    );
}
