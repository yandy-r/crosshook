use super::*;

fn stats(flags: [bool; 6]) -> MangoHudStats {
    let [gpu_stats, cpu_stats, ram, frametime, battery, watt] = flags;
    MangoHudStats {
        gpu_stats,
        cpu_stats,
        ram,
        frametime,
        battery,
        watt,
    }
}

fn preset(
    id: &str,
    fps_limit: Option<u32>,
    flags: [bool; 6],
    position: Option<&str>,
) -> MangoHudPreset {
    MangoHudPreset {
        id: id.to_owned(),
        label: format!("Label {id}"),
        description: format!("About {id}"),
        fps_limit,
        stats: stats(flags),
        position: position.map(str::to_owned),
    }
}

/// The shipped catalog (`assets/default_mangohud_presets.toml`) as of this
/// change; the bridge tests replay core's live catalog too.
fn shipped() -> Vec<MangoHudPreset> {
    vec![
        preset(
            "minimal",
            Some(0),
            [false, false, false, true, false, false],
            None,
        ),
        preset(
            "performance",
            None,
            [true, true, true, true, false, false],
            None,
        ),
        preset(
            "battery",
            None,
            [true, false, false, false, true, true],
            Some("bottom-left"),
        ),
    ]
}

#[test]
fn positions_round_trip_their_values_in_classic_order() {
    let values: Vec<&str> = MangoHudPosition::ALL.iter().map(|p| p.value()).collect();
    assert_eq!(
        values,
        [
            "top-left",
            "top-center",
            "top-right",
            "bottom-left",
            "bottom-center",
            "bottom-right"
        ]
    );
    let labels: Vec<&str> = MangoHudPosition::ALL.iter().map(|p| p.label()).collect();
    assert_eq!(
        labels,
        [
            "Top Left",
            "Top Center",
            "Top Right",
            "Bottom Left",
            "Bottom Center",
            "Bottom Right"
        ]
    );
    for position in MangoHudPosition::ALL {
        assert_eq!(MangoHudPosition::parse(position.value()), Some(position));
    }
    assert_eq!(MangoHudPosition::parse(""), None);
    assert_eq!(MangoHudPosition::parse("middle"), None);
    assert_eq!(MangoHudPosition::parse("Top-Left"), None);
}

#[test]
fn stats_have_classic_labels_and_toggle_one_flag() {
    let labels: Vec<&str> = MangoHudStat::ALL.iter().map(|s| s.label()).collect();
    assert_eq!(
        labels,
        [
            "GPU stats",
            "CPU stats",
            "RAM usage",
            "Frame time",
            "Battery",
            "Power draw (watts)"
        ]
    );
    let record = MangoHudRecord::default();
    for (index, stat) in MangoHudStat::ALL.into_iter().enumerate() {
        let next = record.with_stat(stat, true);
        for (other_index, other) in MangoHudStat::ALL.into_iter().enumerate() {
            assert_eq!(next.stats.get(other), index == other_index, "{stat:?}");
        }
        assert_eq!(next.with_stat(stat, false), record);
        assert!(!stat.id().is_empty());
    }
}

#[test]
fn every_shipped_preset_round_trips_apply_then_detect() {
    let presets = shipped();
    for enabled in [false, true] {
        let base = MangoHudRecord {
            enabled,
            fps_limit: Some(144),
            stats: stats([false; 6]),
            position: Some(MangoHudPosition::TopRight),
        };
        for preset in &presets {
            let applied = base.with_preset(preset);
            assert_eq!(applied.enabled, enabled, "{} keeps enabled", preset.id);
            assert_eq!(
                applied.active_preset(&presets).map(|p| p.id.as_str()),
                Some(preset.id.as_str())
            );
        }
    }
}

#[test]
fn a_record_matching_no_preset_is_custom() {
    let presets = shipped();
    let record = MangoHudRecord::default().with_preset(&presets[1]);
    assert!(record.matches(&presets[1]));
    // One flag, the FPS limit or the position off: Custom.
    assert_eq!(
        record
            .with_stat(MangoHudStat::Watt, true)
            .active_preset(&presets),
        None
    );
    let limited = MangoHudRecord {
        fps_limit: Some(60),
        ..record.clone()
    };
    assert_eq!(limited.active_preset(&presets), None);
    let moved = MangoHudRecord {
        position: Some(MangoHudPosition::TopLeft),
        ..record
    };
    assert_eq!(moved.active_preset(&presets), None);
    // `Some(0)` is not "no limit" for detection.
    let minimal = MangoHudRecord::default().with_preset(&presets[0]);
    assert_eq!(minimal.fps_limit, Some(0));
    let unlimited = MangoHudRecord {
        fps_limit: None,
        ..minimal
    };
    assert_eq!(unlimited.active_preset(&presets), None);
}

#[test]
fn an_unknown_preset_position_applies_as_default_and_still_matches() {
    let odd = preset("odd", None, [true; 6], Some("center"));
    assert_eq!(odd.parsed_position(), None);
    let applied = MangoHudRecord {
        position: Some(MangoHudPosition::BottomRight),
        ..MangoHudRecord::default()
    }
    .with_preset(&odd);
    assert_eq!(applied.position, None);
    assert!(applied.matches(&odd));
    // The first matching preset wins.
    let twin = preset("twin", None, [true; 6], None);
    let presets = [odd, twin];
    assert_eq!(
        applied.active_preset(&presets).map(|p| p.id.as_str()),
        Some("odd")
    );
}

#[test]
fn the_activation_hint_needs_the_config_on_and_the_overlay_off() {
    let on = MangoHudRecord {
        enabled: true,
        ..MangoHudRecord::default()
    };
    assert_eq!(on.activation_hint(false), Some(ACTIVATION_HINT));
    assert_eq!(on.activation_hint(true), None);
    assert_eq!(MangoHudRecord::default().activation_hint(false), None);
    assert!(overlay_enabled(&[
        "a".to_owned(),
        OVERLAY_OPTION_ID.to_owned()
    ]));
    assert!(!overlay_enabled(&["show_mangohud".to_owned()]));
    assert!(ACTIVATION_HINT.starts_with("Enable \u{201c}MangoHud overlay\u{201d}"));
}

#[test]
fn the_method_note_is_for_steam_launches_only() {
    assert_eq!(method_note(LaunchMethod::SteamApplaunch), Some(METHOD_NOTE));
    assert_eq!(method_note(LaunchMethod::ProtonRun), None);
    assert_eq!(method_note(LaunchMethod::Native), None);
}

#[test]
fn the_body_is_disabled_while_off_or_unavailable() {
    let available = CapabilityGate::default();
    let unavailable = CapabilityGate {
        unavailable: true,
        ..CapabilityGate::default()
    };
    let on = MangoHudRecord {
        enabled: true,
        ..MangoHudRecord::default()
    };
    assert!(!on.body_disabled(&available));
    assert!(on.body_disabled(&unavailable));
    assert!(MangoHudRecord::default().body_disabled(&available));
}

#[test]
fn fps_text_parses_digits_and_refuses_anything_else() {
    assert_eq!(parse_fps_limit(""), Ok(None));
    assert_eq!(parse_fps_limit("   "), Ok(None));
    assert_eq!(parse_fps_limit("0"), Ok(Some(0)));
    assert_eq!(parse_fps_limit(" 60 "), Ok(Some(60)));
    assert_eq!(parse_fps_limit("4294967295"), Ok(Some(u32::MAX)));
    for bad in ["-5", "+5", "6.5", "60fps", "abc", "4294967296", "1 2"] {
        assert_eq!(parse_fps_limit(bad), Err(FPS_INVALID), "{bad}");
    }
    assert_eq!(fps_text(None), "");
    assert_eq!(fps_text(Some(0)), "0");
    assert_eq!(fps_text(Some(144)), "144");
}
