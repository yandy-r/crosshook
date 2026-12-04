//! Bridge mapping tests: patches touch only their fields, layout keys
//! and the SteamGridDB key survive, and merges keep the newest value.

use crosshook_core::settings::{AppSettingsData, UiRenderer};
use crosshook_view_model::settings::{
    PageIntent, RendererChoice, RendererSource, SettingsPageModel, SettingsPatch,
};
use crosshook_view_model::ViewModel;

use super::{apply_patch, merge_patch, snapshot_from};
use crate::platform::renderer::{DecisionReason, Renderer, RequestSource};

#[test]
fn gl_fallback_shows_the_active_cpu_renderer_without_a_restart_banner() {
    let mut data = AppSettingsData::default();
    data.ui.renderer = UiRenderer::Gl;
    let mut plan = crate::bridge::startup::missing_plan();
    plan.renderer = Renderer::Lavapipe;
    plan.requested = Renderer::Gl;
    plan.source = RequestSource::Fallback;
    plan.request_source = RequestSource::Settings;
    plan.reason = DecisionReason::NoWindow { auto: false };
    let snapshot = snapshot_from(
        &data,
        String::new(),
        String::new(),
        false,
        Default::default(),
        String::new(),
        &plan,
    );
    assert_eq!(snapshot.renderer.requested, RendererChoice::Gl);
    assert_eq!(snapshot.renderer.effective, RendererChoice::Lavapipe);
    assert_eq!(snapshot.renderer.source, RendererSource::Settings);
    let mut model = SettingsPageModel::new();
    model.reduce(PageIntent::Loaded(snapshot));
    assert!(!model.renderer_restart_needed());
}

#[test]
fn a_patch_touches_only_its_named_fields() {
    let mut data = AppSettingsData::default();
    data.steamgriddb_api_key = Some("keep-me".to_owned());
    data.ui.sidebar_collapsed = true;
    data.ui.inspector_width = 400;
    data.ui.palette_recent = vec!["library".to_owned()];
    data.log_filter = "info".to_owned();

    apply_patch(
        &mut data,
        &SettingsPatch {
            renderer: Some(RendererChoice::Gl),
            ..Default::default()
        },
    );

    assert_eq!(data.ui.renderer, UiRenderer::Gl);
    assert_eq!(data.steamgriddb_api_key.as_deref(), Some("keep-me"));
    assert!(data.ui.sidebar_collapsed);
    assert_eq!(data.ui.inspector_width, 400);
    assert_eq!(data.ui.palette_recent, ["library"]);
    assert_eq!(data.log_filter, "info");
}

#[test]
fn renderer_spellings_round_trip_through_core() {
    for choice in RendererChoice::ALL {
        let mut data = AppSettingsData::default();
        apply_patch(
            &mut data,
            &SettingsPatch {
                renderer: Some(*choice),
                ..Default::default()
            },
        );
        assert_eq!(data.ui.renderer.as_str(), choice.as_str(), "{choice:?}");
    }
    // Legacy spellings still parse as their modern renderer.
    assert_eq!(RendererChoice::parse("wgpu"), Some(RendererChoice::Vulkan));
    assert_eq!(
        RendererChoice::parse("tiny-skia"),
        Some(RendererChoice::LlvmpipeGl)
    );
}

#[test]
fn merging_keeps_the_newest_value_of_each_field() {
    let mut patch = SettingsPatch {
        default_proton_path: Some("/old".to_owned()),
        auto_load_last_profile: Some(true),
        ..Default::default()
    };
    merge_patch(
        &mut patch,
        SettingsPatch {
            default_proton_path: Some("/new".to_owned()),
            ..Default::default()
        },
    );
    assert_eq!(patch.default_proton_path.as_deref(), Some("/new"));
    assert_eq!(patch.auto_load_last_profile, Some(true));
}
