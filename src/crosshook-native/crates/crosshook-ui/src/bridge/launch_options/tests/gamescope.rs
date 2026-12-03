//! The gamescope section save against the real `ProfileWriter`: every field
//! written through the native path and read back with the predicted
//! revision, byte parity with Classic's `profile_save_gamescope_config`, and
//! the section's unknown keys kept.

use crosshook_view_model::launch::options::gamescope::RESOLUTION_PRESETS;
use crosshook_view_model::launch::options::{
    GamescopeFilter, GamescopeFlag, GamescopeNumber, GamescopeRecord, ResolutionTarget,
};

use super::*;

fn job(record: GamescopeRecord, expected: Option<RevisionHash>) -> GamescopeSaveJob {
    RecordSaveJob {
        origin: crosshook_app::WriteOrigin::new(1, 1),
        name: GAME.to_owned(),
        record,
        expected,
        keep_mine: false,
    }
}

/// Saves `record` through the port onto the profile as loaded now.
fn save(port: &AppLaunchOptions, record: impl Fn(&GamescopeRecord) -> GamescopeRecord) {
    let load = wait(port.load_gamescope(GAME.to_owned())).expect("load");
    let next = record(&load.record);
    let predicted = gamescope_revision(&load.base, &next);
    let outcome = wait(port.save_gamescope(job(next.clone(), Some(load.revision))));
    let GamescopeSaveOutcome::Committed { loaded, revision } = outcome else {
        panic!("saved: {outcome:?}");
    };
    assert_eq!(revision, predicted, "the revision is predicted");
    assert_eq!(
        loaded.record, next,
        "the re-read record is what was written"
    );
    let reloaded = wait(port.load_gamescope(GAME.to_owned())).expect("reload");
    assert_eq!(reloaded.record, next, "a fresh load reads it back");
    assert_eq!(reloaded.revision, predicted, "the re-read revision");
}

#[test]
fn every_field_saves_through_the_native_path_and_reloads_equal() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    save(&port, |record| GamescopeRecord {
        enabled: true,
        ..record.clone()
    });
    for target in ResolutionTarget::ALL {
        for preset in &RESOLUTION_PRESETS {
            save(&port, |record| {
                record.with_resolution_preset(target, preset.value)
            });
        }
        save(&port, |record| record.with_resolution_preset(target, ""));
    }
    for field in GamescopeNumber::ALL {
        save(&port, |record| {
            record
                .with_filter(Some(GamescopeFilter::Fsr))
                .with_number(field, Some(17))
        });
        assert_eq!(
            GamescopeRecord::from(&on_disk(&fixture, GAME).launch.gamescope).number(field),
            Some(17),
            "{field:?}"
        );
    }
    for filter in GamescopeFilter::ALL {
        save(&port, |record| record.with_filter(Some(filter)));
        assert_eq!(
            GamescopeRecord::from(&on_disk(&fixture, GAME).launch.gamescope).upscale_filter,
            Some(filter)
        );
    }
    save(&port, |record| record.with_filter(None));
    for flag in [
        GamescopeFlag::Fullscreen,
        GamescopeFlag::Borderless,
        GamescopeFlag::GrabCursor,
        GamescopeFlag::ForceGrabCursor,
        GamescopeFlag::Hdr,
        GamescopeFlag::AllowNested,
    ] {
        save(&port, |record| record.with_flag(flag, true));
        assert!(GamescopeRecord::from(&on_disk(&fixture, GAME).launch.gamescope).flag(flag));
    }
    save(&port, |record| GamescopeRecord {
        extra_args: vec!["--expose-wayland".into(), "--hdr-itm-enable".into()],
        ..record.clone()
    });
    let disk = on_disk(&fixture, GAME).launch.gamescope;
    assert_eq!(disk.extra_args, ["--expose-wayland", "--hdr-itm-enable"]);
    assert!(disk.borderless && !disk.fullscreen, "the last of the pair");
    save(&port, |record| GamescopeRecord {
        extra_args: Vec::new(),
        enabled: false,
        ..record.clone()
    });
    assert!(!on_disk(&fixture, GAME).launch.gamescope.enabled);
}

#[test]
fn a_gamescope_save_is_byte_identical_to_classic() {
    let fixture = fixture_app().expect("fixture app");
    let seed = std::fs::read(profile_path(&fixture, GAME)).expect("seed");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let load = wait(port.load_gamescope(GAME.to_owned())).expect("load");
    let record = GamescopeRecord {
        enabled: true,
        frame_rate_limit: Some(60),
        extra_args: vec!["--expose-wayland".into()],
        ..load
            .record
            .with_resolution_preset(ResolutionTarget::Internal, "1280x720")
            .with_resolution_preset(ResolutionTarget::Output, "2560x1440")
            .with_filter(Some(GamescopeFilter::Fsr))
            .with_number(GamescopeNumber::FsrSharpness, Some(5))
            .with_flag(GamescopeFlag::Fullscreen, true)
            .with_flag(GamescopeFlag::Hdr, true)
    };
    let outcome = wait(port.save_gamescope(job(record.clone(), Some(load.revision))));
    assert!(
        matches!(outcome, GamescopeSaveOutcome::Committed { .. }),
        "{outcome:?}"
    );
    let native = std::fs::read(profile_path(&fixture, GAME)).expect("native bytes");

    // Classic: `profile_save_gamescope_config(name, profile.launch.gamescope)`.
    std::fs::write(profile_path(&fixture, GAME), &seed).expect("restore seed");
    let mut config = on_disk(&fixture, GAME).launch.gamescope;
    record.apply_to(&mut config);
    let writer = fixture.app().services().profiles.clone();
    run_on_app(&fixture, async move {
        writer.save_gamescope_config(GAME.to_owned(), config).await
    })
    .expect("classic save");
    let classic = std::fs::read(profile_path(&fixture, GAME)).expect("classic bytes");
    assert_eq!(
        String::from_utf8_lossy(&native),
        String::from_utf8_lossy(&classic),
        "the native gamescope save writes Classic's bytes"
    );
}

#[test]
fn unknown_gamescope_keys_survive_a_save() {
    let fixture = fixture_app().expect("fixture app");
    // Give `[launch.gamescope]` a key GamescopeConfig does not know.
    let mut text = toml_text(&fixture, GAME);
    assert!(!text.contains("[launch.gamescope]"));
    text.push_str("\n[launch.gamescope]\nenabled = false\ncustom_key = \"kept\"\n");
    std::fs::write(profile_path(&fixture, GAME), text).expect("seed an unknown key");
    assert!(toml_text(&fixture, GAME).contains("custom_key"));

    let port = AppLaunchOptions::for_fixture(&fixture);
    save(&port, |record| GamescopeRecord {
        enabled: true,
        ..record.with_flag(GamescopeFlag::GrabCursor, true)
    });
    let disk = on_disk(&fixture, GAME).launch.gamescope;
    assert!(disk.enabled && disk.grab_cursor);
    assert!(toml_text(&fixture, GAME).contains("custom_key = \"kept\""));
    assert_eq!(
        disk.extra
            .get("custom_key")
            .and_then(|value| value.as_str()),
        Some("kept"),
        "the unknown key is still on disk"
    );
}
