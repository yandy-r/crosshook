use super::*;
use crate::settings::AppSettingsData;

fn populated_ui() -> UiSettings {
    UiSettings {
        library_view_mode: Some(LibraryViewMode::List),
        window_width: Some(1440),
        window_height: Some(900),
        ui_scale: 1.25,
        density: UiDensity::Compact,
        renderer: UiRenderer::LlvmpipeGl,
        gpu_device: Some("0x2d18".into()),
        controller_mode: ControllerMode::On,
        sidebar_collapsed: true,
        inspector_width: 480,
        console_drawer_height: 400,
        panes: [
            ("library.detail".to_owned(), PanePrefs::new(360, false)),
            ("profile_editor-log".to_owned(), PanePrefs::new(200, true)),
        ]
        .into(),
        palette_recent: vec!["route:library".into(), "profile:launch-current".into()],
        extra: toml::Table::new(),
    }
}

#[test]
fn every_ui_key_round_trips_and_second_save_is_stable() -> Result<(), Box<dyn std::error::Error>> {
    let mut settings = AppSettingsData {
        ui: populated_ui(),
        ..Default::default()
    };
    settings.ui.extra.insert("future".into(), true.into());

    let serialized = toml::to_string_pretty(&settings)?;
    let restored: AppSettingsData = toml::from_str(&serialized)?;

    assert_eq!(restored, settings);
    assert_eq!(toml::to_string_pretty(&restored)?, serialized);
    assert!(serialized.contains("renderer = \"llvmpipe-gl\""));
    assert!(serialized.contains("gpu_device = \"0x2d18\""));
    assert!(!serialized.contains("llvmpipe_gl"));
    assert!(
        serialized.contains("[ui.panes.\"library.detail\"]"),
        "{serialized}"
    );
    assert!(
        serialized.contains("[ui.panes.profile_editor-log]"),
        "{serialized}"
    );
    assert_eq!(restored.ui.panes, populated_ui().panes);
    Ok(())
}

#[test]
fn unset_options_are_omitted() -> Result<(), Box<dyn std::error::Error>> {
    let settings = UiSettings::default();
    let serialized = toml::to_string_pretty(&settings)?;

    for key in [
        "library_view_mode",
        "window_width",
        "window_height",
        "gpu_device",
        "panes",
    ] {
        assert!(!serialized.contains(key), "unexpected optional key: {key}");
    }
    assert_eq!(toml::from_str::<UiSettings>(&serialized)?, settings);
    assert_eq!(settings.library_view_mode, None);
    assert_eq!(
        populated_ui().library_view_mode,
        Some(LibraryViewMode::List)
    );
    Ok(())
}

#[test]
fn all_enum_values_have_exact_persisted_spellings() -> Result<(), Box<dyn std::error::Error>> {
    macro_rules! check_values {
        ($field:ident, $ty:ident, [$($variant:ident),+]) => {
            for value in [$($ty::$variant),+] {
                assert_eq!($ty::parse(value.as_str()), Some(value));
                assert_eq!($ty::parse(&format!(" {}", value.as_str())), None);
                assert_eq!($ty::parse(&value.as_str().to_uppercase()), None);
                let settings = UiSettings { $field: value, ..Default::default() };
                let serialized = toml::to_string_pretty(&settings)?;
                assert_eq!(toml::from_str::<UiSettings>(&serialized)?, settings);
            }
        };
    }
    for mode in [LibraryViewMode::Grid, LibraryViewMode::List] {
        assert_eq!(LibraryViewMode::parse(mode.as_str()), Some(mode));
        let settings = UiSettings {
            library_view_mode: Some(mode),
            ..Default::default()
        };
        assert_eq!(
            toml::from_str::<UiSettings>(&toml::to_string_pretty(&settings)?)?,
            settings
        );
    }
    assert_eq!(LibraryViewMode::parse(" Grid"), None);
    assert_eq!(LibraryViewMode::parse("grid "), None);
    assert_eq!(UiRenderer::parse("llvmpipe_gl"), None);
    check_values!(density, UiDensity, [Compact, Comfortable, Spacious]);
    check_values!(
        renderer,
        UiRenderer,
        [Auto, Vulkan, Gl, Lavapipe, LlvmpipeGl]
    );
    check_values!(controller_mode, ControllerMode, [Auto, On, Off]);
    Ok(())
}

#[test]
fn numeric_clamps_preserve_boundaries_and_clamp_outside_them() {
    type ClampCase = (fn(u32) -> u32, u32, u32);
    let cases: [ClampCase; 4] = [
        (clamp_window_width, UI_WINDOW_WIDTH_MIN, UI_WINDOW_WIDTH_MAX),
        (
            clamp_window_height,
            UI_WINDOW_HEIGHT_MIN,
            UI_WINDOW_HEIGHT_MAX,
        ),
        (
            clamp_inspector_width,
            UI_INSPECTOR_WIDTH_MIN,
            UI_INSPECTOR_WIDTH_MAX,
        ),
        (
            clamp_console_drawer_height,
            UI_CONSOLE_DRAWER_HEIGHT_MIN,
            UI_CONSOLE_DRAWER_HEIGHT_MAX,
        ),
    ];
    for (clamp, min, max) in cases {
        for (input, expected) in [(min - 1, min), (min, min), (max, max), (max + 1, max)] {
            assert_eq!(clamp(input), expected, "input: {input}");
        }
        assert_eq!(clamp(0), min);
        assert_eq!(clamp(u32::MAX), max);
    }
    for (input, expected) in [
        (UI_SCALE_MIN - 0.25, UI_SCALE_MIN),
        (UI_SCALE_MIN, UI_SCALE_MIN),
        (UI_SCALE_MAX, UI_SCALE_MAX),
        (UI_SCALE_MAX + 0.25, UI_SCALE_MAX),
        (f64::NAN, UI_SCALE_DEFAULT),
        (f64::INFINITY, UI_SCALE_DEFAULT),
        (f64::NEG_INFINITY, UI_SCALE_DEFAULT),
    ] {
        assert_eq!(clamp_ui_scale(input), expected, "input: {input}");
    }
}

#[test]
fn normalize_clamps_every_number_sanitizes_palette_and_reports_only_changes() {
    let mut settings = UiSettings {
        window_width: Some(0),
        window_height: Some(u32::MAX),
        ui_scale: f64::NAN,
        inspector_width: 0,
        console_drawer_height: u32::MAX,
        palette_recent: vec![
            "route:library".into(),
            "invalid id".into(),
            "route:library".into(),
        ],
        ..Default::default()
    };

    assert!(settings.normalize());
    assert_eq!(settings.window_width, Some(UI_WINDOW_WIDTH_MIN));
    assert_eq!(settings.window_height, Some(UI_WINDOW_HEIGHT_MAX));
    assert_eq!(settings.ui_scale, UI_SCALE_DEFAULT);
    assert_eq!(settings.inspector_width, UI_INSPECTOR_WIDTH_MIN);
    assert_eq!(settings.console_drawer_height, UI_CONSOLE_DRAWER_HEIGHT_MAX);
    assert_eq!(settings.palette_recent, ["route:library"]);
    assert!(!settings.normalize());
    assert!(!UiSettings::default().normalize());

    let mut palette_only = UiSettings {
        palette_recent: vec!["route:library".into(), "route:library".into()],
        ..Default::default()
    };
    assert!(palette_only.normalize());
    assert!(!palette_only.normalize());
}

#[test]
fn palette_normalization_keeps_first_occurrence_and_caps_at_twenty() {
    let expected: Vec<String> = (0..PALETTE_RECENT_MAX)
        .map(|n| format!("route:item-{n}"))
        .collect();
    let mut settings = UiSettings::default();
    for n in 0..25 {
        let id = format!("route:item-{n}");
        settings.palette_recent.push(id.clone());
        settings.palette_recent.push(id);
    }

    assert!(settings.normalize());
    assert_eq!(settings.palette_recent, expected);
    assert!(!settings.normalize());
}

#[test]
fn debug_reports_counts_without_palette_ids_or_unknown_keys_and_values() {
    let mut settings = AppSettingsData {
        steamgriddb_api_key: Some("debug-api-key-sentinel".into()),
        ui: populated_ui(),
        ..Default::default()
    };
    settings
        .extra
        .insert("top-secret-key".into(), "top-secret-value".into());
    settings
        .ui
        .extra
        .insert("ui-secret-key".into(), "ui-secret-value".into());

    for debug in [format!("{:?}", settings.ui), format!("{settings:?}")] {
        for secret in [
            "debug-api-key-sentinel",
            "top-secret-key",
            "top-secret-value",
            "ui-secret-key",
            "ui-secret-value",
            "route:library",
            "profile:launch-current",
        ] {
            assert!(!debug.contains(secret), "Debug leaked {secret}");
        }
        assert!(debug.contains("palette_recent: 2"));
        assert!(debug.contains("extra: 1"));
        assert!(debug.contains("inspector_width: 480"));
        assert!(debug.contains("panes: 2"));
        assert!(!debug.contains("library.detail"), "Debug leaked a pane id");
    }
}

#[test]
fn legacy_renderer_spellings_read_as_their_adr_0006_equivalents() {
    assert_eq!(UiRenderer::parse("wgpu"), Some(UiRenderer::Vulkan));
    assert_eq!(UiRenderer::parse("tiny-skia"), Some(UiRenderer::LlvmpipeGl));
    assert_eq!(UiRenderer::parse("software"), Some(UiRenderer::Lavapipe));
    assert_eq!(UiRenderer::Lavapipe.as_str(), "lavapipe");
    assert_eq!(UiRenderer::Vulkan.as_str(), "vulkan");
    assert_eq!(UiRenderer::LlvmpipeGl.as_str(), "llvmpipe-gl");
}

#[test]
fn loads_legacy_renderer_and_device_from_settings_file() {
    let directory = tempfile::tempdir().unwrap();
    let store = crate::settings::SettingsStore::with_base_path(directory.path().to_path_buf());
    for (alias, renderer) in [
        ("wgpu", UiRenderer::Vulkan),
        ("software", UiRenderer::Lavapipe),
        ("tiny-skia", UiRenderer::LlvmpipeGl),
    ] {
        std::fs::write(
            store.settings_path(),
            format!("[ui]\nrenderer = \"{alias}\"\ngpu_device = \"0x2d18\"\n"),
        )
        .unwrap();
        let settings = store.load().unwrap();
        assert_eq!(settings.ui.renderer, renderer, "{alias}");
        assert_eq!(settings.ui.gpu_device.as_deref(), Some("0x2d18"));
    }
}

#[test]
fn gpu_device_ids_normalize_to_lowercase_0x_form() {
    assert_eq!(normalize_gpu_device_id("0x2D18").as_deref(), Some("0x2d18"));
    assert_eq!(normalize_gpu_device_id("0X7550").as_deref(), Some("0x7550"));
    assert_eq!(normalize_gpu_device_id("abcd").as_deref(), Some("0xabcd"));
    for invalid in ["", "0x", "0x123", "0x12345", "zzzz", " 0x2d18", "0x2d1g"] {
        assert_eq!(normalize_gpu_device_id(invalid), None, "{invalid:?}");
    }
}

#[test]
fn normalize_drops_an_invalid_gpu_device() {
    let mut settings = UiSettings {
        gpu_device: Some("nvidia".into()),
        ..Default::default()
    };
    assert!(settings.normalize());
    assert_eq!(settings.gpu_device, None);
    settings.gpu_device = Some("0X2D18".into());
    assert!(settings.normalize());
    assert_eq!(settings.gpu_device.as_deref(), Some("0x2d18"));
    assert!(!settings.normalize());
}

#[test]
fn pane_size_clamp_preserves_boundaries_and_clamps_outside_them() {
    for (input, expected) in [
        (0, UI_PANE_SIZE_MIN),
        (UI_PANE_SIZE_MIN, UI_PANE_SIZE_MIN),
        (UI_PANE_SIZE_MAX, UI_PANE_SIZE_MAX),
        (UI_PANE_SIZE_MAX + 1, UI_PANE_SIZE_MAX),
        (u32::MAX, UI_PANE_SIZE_MAX),
    ] {
        assert_eq!(clamp_pane_size(input), expected, "input: {input}");
    }
}

#[test]
fn pane_ids_are_short_lowercase_ascii() {
    let longest = "a".repeat(UI_PANE_ID_MAX_BYTES);
    for id in ["a", "library.detail", "profile_editor-log", "0", &longest] {
        assert!(is_valid_pane_id(id), "rejected valid id: {id}");
    }
    let too_long = "a".repeat(UI_PANE_ID_MAX_BYTES + 1);
    for id in ["", "Library", "a b", "a:b", "a/b", "é", "a\n", &too_long] {
        assert!(!is_valid_pane_id(id), "accepted invalid id: {id:?}");
    }
}

#[test]
fn normalize_clamps_pane_sizes_drops_invalid_ids_and_caps_entries() {
    let pane = |size| PanePrefs::new(size, false);
    let mut settings = UiSettings::default();
    settings.panes.insert("small".into(), pane(0));
    settings.panes.insert("large".into(), pane(u32::MAX));
    settings.panes.insert("Bad Id".into(), pane(100));

    assert!(settings.normalize());
    assert_eq!(settings.panes["small"].size, UI_PANE_SIZE_MIN);
    assert_eq!(settings.panes["large"].size, UI_PANE_SIZE_MAX);
    assert!(!settings.panes.contains_key("Bad Id"));
    assert!(!settings.normalize());

    let mut crowded = UiSettings::default();
    for n in 0..UI_PANES_MAX + 3 {
        crowded.panes.insert(format!("pane-{n:03}"), pane(100));
    }
    assert!(crowded.normalize());
    assert_eq!(crowded.panes.len(), UI_PANES_MAX);
    assert!(crowded.panes.contains_key("pane-000"));
    assert!(!crowded.normalize());
}

/// An older build has no `panes` field: it holds `[ui.panes]` in `extra` and
/// writes it back; this build then reads it as typed panes.
#[test]
fn older_builds_keep_panes_through_the_unknown_key_passthrough(
) -> Result<(), Box<dyn std::error::Error>> {
    let source =
        "[ui.panes.library-detail]\nsize = 360\ncollapsed = true\n\n[ui.panes.log]\nsize = 120\n";
    let mut older = AppSettingsData::default();
    older.ui.extra.insert(
        "panes".into(),
        toml::from_str::<toml::Table>(source)?["ui"]["panes"].clone(),
    );

    let written = toml::to_string_pretty(&older)?;
    assert!(written.contains("[ui.panes.library-detail]"), "{written}");
    let current: AppSettingsData = toml::from_str(&written)?;
    assert!(current.ui.extra.is_empty());
    assert_eq!(
        current.ui.panes["library-detail"],
        PanePrefs::new(360, true)
    );
    assert_eq!(current.ui.panes["log"], PanePrefs::new(120, false));
    Ok(())
}
