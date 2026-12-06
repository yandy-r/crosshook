use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use super::*;
use crate::platform::renderer::loader::{
    EGL_VENDOR_FILES, LIBGL_ALWAYS_SOFTWARE, VK_DRIVER_FILES, VK_ICD_FILENAMES,
};

#[derive(Default)]
struct Env(BTreeMap<String, String>);
impl EnvAccess for Env {
    fn get(&self, key: &str) -> Option<OsString> {
        self.0.get(key).map(OsString::from)
    }
    fn set(&mut self, key: &str, value: &str) {
        self.0.insert(key.to_owned(), value.to_owned());
    }
    fn remove(&mut self, key: &str) {
        self.0.remove(key);
    }
}
impl Env {
    fn with(pairs: &[(&str, &str)]) -> Self {
        Self(
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        )
    }
    fn value(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }
}

struct Files(HashSet<PathBuf>);
impl FileProbe for Files {
    fn is_file(&self, path: &Path) -> bool {
        self.0.contains(path)
    }
}
fn mesa() -> Files {
    let arch = std::env::consts::ARCH;
    Files(
        [
            format!("/usr/share/vulkan/icd.d/lvp_icd.{arch}.json"),
            "/usr/share/glvnd/egl_vendor.d/50_mesa.json".to_owned(),
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect(),
    )
}
fn inputs(flag: Option<&str>, settings: Option<&str>) -> RendererInputs {
    RendererInputs {
        flag: flag.map(str::to_owned),
        settings: settings.map(str::to_owned),
        gpu_device: None,
        ..RendererInputs::default()
    }
}

#[test]
fn default_is_auto_and_touches_nothing() {
    let mut env = Env::default();
    let plan = apply(&RendererInputs::default(), &mut env, &mesa());
    assert_eq!(
        (plan.renderer, plan.source),
        (Renderer::Auto, RequestSource::Default)
    );
    assert!(plan.applied.is_empty() && plan.warnings.is_empty());
    assert!(env.0.is_empty());
}

#[test]
fn flag_beats_env_beats_settings() {
    let mut env = Env::with(&[(RENDERER_ENV, "lavapipe")]);
    let plan = apply(&inputs(Some("gl"), Some("llvmpipe-gl")), &mut env, &mesa());
    assert_eq!(
        (plan.renderer, plan.source),
        (Renderer::Gl, RequestSource::Flag)
    );

    let mut env = Env::with(&[(RENDERER_ENV, "lavapipe")]);
    let plan = apply(&inputs(None, Some("gl")), &mut env, &mesa());
    assert_eq!(
        (plan.renderer, plan.source),
        (Renderer::Lavapipe, RequestSource::Env)
    );

    let mut env = Env::with(&[(RENDERER_ENV, "")]);
    let plan = apply(&inputs(None, Some("gl")), &mut env, &mesa());
    assert_eq!(
        (plan.renderer, plan.source),
        (Renderer::Gl, RequestSource::Settings)
    );
}

#[test]
fn invalid_value_warns_without_echoing_it_and_falls_back_to_auto() {
    let mut env = Env::with(&[(RENDERER_ENV, "SECRET-metal")]);
    let plan = apply(&inputs(None, Some("gl")), &mut env, &mesa());
    assert_eq!(
        (plan.renderer, plan.source),
        (Renderer::Auto, RequestSource::Env)
    );
    assert_eq!(plan.warnings.len(), 1);
    assert!(!plan.warnings[0].contains("SECRET"));
    assert!(plan.applied.is_empty());
}

#[test]
fn explicit_loader_variables_win_over_the_mapping() {
    // Either Vulkan variable keeps both: VK_DRIVER_FILES would otherwise
    // shadow the user's VK_ICD_FILENAMES.
    let mut env = Env::with(&[(VK_ICD_FILENAMES, "/custom.json")]);
    let plan = apply(&inputs(Some("lavapipe"), None), &mut env, &mesa());
    assert_eq!(env.value(VK_ICD_FILENAMES), Some("/custom.json"));
    assert_eq!(env.value(VK_DRIVER_FILES), None);
    assert_eq!(plan.kept_explicit, [VK_ICD_FILENAMES]);
    // Only the software-GL half of the lavapipe mapping applies.
    assert_eq!(plan.applied, [EGL_VENDOR_FILES, LIBGL_ALWAYS_SOFTWARE]);

    let mut env = Env::with(&[(LIBGL_ALWAYS_SOFTWARE, "0")]);
    let plan = apply(&inputs(Some("llvmpipe-gl"), None), &mut env, &mesa());
    assert_eq!(env.value(LIBGL_ALWAYS_SOFTWARE), Some("0"));
    assert_eq!(env.value(VK_DRIVER_FILES), Some("/dev/null"));
    assert_eq!(plan.kept_explicit, [LIBGL_ALWAYS_SOFTWARE]);
}

#[test]
fn fallback_marker_forces_its_renderer_and_is_consumed() {
    let mut env = Env::with(&[
        (FALLBACK_ATTEMPT_ENV, "llvmpipe-gl"),
        (FALLBACK_REASON_ENV, "lavapipe: no window"),
        (VK_ICD_FILENAMES, "/user.json"),
        (RENDERER_ENV, "gl"),
    ]);
    let plan = apply(&inputs(Some("vulkan"), None), &mut env, &mesa());
    assert_eq!(
        (plan.renderer, plan.source),
        (Renderer::LlvmpipeGl, RequestSource::Fallback)
    );
    assert_eq!(plan.attempted, Some(Renderer::LlvmpipeGl));
    assert_eq!(plan.fallback_reason.as_deref(), Some("lavapipe: no window"));
    assert_eq!(env.value(VK_ICD_FILENAMES), Some("/dev/null"));
    assert_eq!(env.value(LIBGL_ALWAYS_SOFTWARE), Some("1"));
    assert!(env.value(EGL_VENDOR_FILES).is_some());
    assert!(env.value(FALLBACK_ATTEMPT_ENV).is_none());
    assert!(env.value(FALLBACK_REASON_ENV).is_none());
    assert!(plan.kept_explicit.is_empty());
}

#[test]
fn unavailable_cpu_driver_warns_and_runs_auto() {
    let mut env = Env::default();
    let plan = apply(
        &inputs(Some("lavapipe"), None),
        &mut env,
        &Files(HashSet::new()),
    );
    assert_eq!(plan.renderer, Renderer::Auto);
    assert_eq!(plan.source, RequestSource::Flag);
    assert!(plan.warnings[0].contains("lavapipe"));
    assert!(env.0.is_empty());
}

#[test]
fn gpu_device_maps_to_zed_device_id_on_gpu_renderers_only() {
    let mut with_device = inputs(None, None);
    with_device.gpu_device = Some("0x2d18".into());
    let mut env = Env::default();
    let plan = apply(&with_device, &mut env, &mesa());
    assert_eq!(env.value(ZED_DEVICE_ID), Some("0x2d18"));
    assert_eq!(plan.applied, [ZED_DEVICE_ID]);

    with_device.flag = Some("lavapipe".into());
    let mut env = Env::default();
    apply(&with_device, &mut env, &mesa());
    assert_eq!(env.value(ZED_DEVICE_ID), None);

    with_device.flag = None;
    let mut env = Env::with(&[(ZED_DEVICE_ID, "0x7550")]);
    let plan = apply(&with_device, &mut env, &mesa());
    assert_eq!(env.value(ZED_DEVICE_ID), Some("0x7550"));
    assert_eq!(plan.kept_explicit, [ZED_DEVICE_ID]);
}

#[test]
fn forced_fallback_drops_an_exported_gpu_preference() {
    let mut env = Env::with(&[
        (FALLBACK_ATTEMPT_ENV, "llvmpipe-gl"),
        (ZED_DEVICE_ID, "0x2d18"),
    ]);
    let plan = apply(&RendererInputs::default(), &mut env, &mesa());
    assert_eq!(plan.renderer, Renderer::LlvmpipeGl);
    assert_eq!(env.value(ZED_DEVICE_ID), None);
}

fn originals(plan: &RendererPlan) -> Vec<(&'static str, Option<&str>)> {
    plan.originals
        .iter()
        .map(|(key, value)| (*key, value.as_deref().and_then(|v| v.to_str())))
        .collect()
}

#[test]
fn originals_record_only_what_this_process_changed() {
    let mut env = Env::with(&[(LIBGL_ALWAYS_SOFTWARE, "0")]);
    let plan = apply(&inputs(Some("llvmpipe-gl"), None), &mut env, &mesa());
    assert_eq!(
        originals(&plan),
        [
            (VK_DRIVER_FILES, None),
            (VK_ICD_FILENAMES, None),
            (EGL_VENDOR_FILES, None)
        ]
    );
}

#[test]
fn originals_keep_the_user_values_a_forced_fallback_replaced_or_removed() {
    let mut env = Env::with(&[
        (FALLBACK_ATTEMPT_ENV, "llvmpipe-gl"),
        (VK_ICD_FILENAMES, "/user.json"),
        (ZED_DEVICE_ID, "0x2d18"),
    ]);
    let plan = apply(&RendererInputs::default(), &mut env, &mesa());
    assert_eq!(env.value(VK_ICD_FILENAMES), Some("/dev/null"));
    assert_eq!(
        originals(&plan),
        [
            (VK_DRIVER_FILES, None),
            (VK_ICD_FILENAMES, Some("/user.json")),
            (EGL_VENDOR_FILES, None),
            (LIBGL_ALWAYS_SOFTWARE, None),
            (ZED_DEVICE_ID, Some("0x2d18")),
        ]
    );
    assert!(!plan.applied.contains(&ZED_DEVICE_ID));
}

#[test]
fn originals_include_a_gpu_preference_this_process_set() {
    let mut with_device = inputs(None, None);
    with_device.gpu_device = Some("0x2d18".into());
    let plan = apply(&with_device, &mut Env::default(), &mesa());
    assert_eq!(originals(&plan), [(ZED_DEVICE_ID, None)]);
}

#[test]
fn invalid_fallback_marker_is_ignored_and_removed() {
    let mut env = Env::with(&[(FALLBACK_ATTEMPT_ENV, "metal")]);
    let plan = apply(&inputs(None, Some("gl")), &mut env, &mesa());
    assert_eq!(
        (plan.renderer, plan.source),
        (Renderer::Gl, RequestSource::Settings)
    );
    assert_eq!(plan.warnings.len(), 1);
    assert!(env.value(FALLBACK_ATTEMPT_ENV).is_none());
}

#[test]
fn the_fallback_auto_marker_is_read_once_and_reaches_the_reason() {
    let mut env = Env::with(&[(FALLBACK_ATTEMPT_ENV, "lavapipe"), (FALLBACK_AUTO_ENV, "1")]);
    let plan = apply(&RendererInputs::default(), &mut env, &mesa());
    assert_eq!(plan.reason, DecisionReason::NoWindow { auto: true });
    assert_eq!(env.value(FALLBACK_AUTO_ENV), None);

    let mut env = Env::with(&[(FALLBACK_ATTEMPT_ENV, "lavapipe")]);
    let plan = apply(&RendererInputs::default(), &mut env, &mesa());
    assert_eq!(plan.reason, DecisionReason::NoWindow { auto: false });
}

#[test]
fn a_cpu_retry_keeps_the_original_gl_request() {
    let mut env = Env::with(&[(FALLBACK_ATTEMPT_ENV, "lavapipe"), (RENDERER_ENV, "vulkan")]);
    let plan = apply(&inputs(Some("gl"), Some("auto")), &mut env, &mesa());
    assert_eq!(plan.renderer, Renderer::Lavapipe);
    assert_eq!(plan.source, RequestSource::Fallback);
    assert_eq!(plan.requested, Renderer::Gl);
    assert_eq!(plan.request_source, RequestSource::Flag);
}

fn lavapipe_only() -> Files {
    let arch = std::env::consts::ARCH;
    Files(
        [format!("/usr/share/vulkan/icd.d/lvp_icd.{arch}.json")]
            .into_iter()
            .map(PathBuf::from)
            .collect(),
    )
}

#[test]
fn lavapipe_makes_gl_software_from_the_flag_and_the_env_var() {
    // A hardware GL adapter outranks a CPU Vulkan one in gpui, so a lavapipe
    // request must leave only Mesa's software GL behind (YAN-2851).
    for (flag, env_value) in [(Some("lavapipe"), None), (None, Some("lavapipe"))] {
        let mut env = Env::with(
            &env_value
                .map(|v| (RENDERER_ENV, v))
                .into_iter()
                .collect::<Vec<_>>(),
        );
        let plan = apply(&inputs(flag, None), &mut env, &mesa());
        assert_eq!(plan.renderer, Renderer::Lavapipe);
        assert_eq!(
            env.value(EGL_VENDOR_FILES),
            Some("/usr/share/glvnd/egl_vendor.d/50_mesa.json")
        );
        assert_eq!(env.value(LIBGL_ALWAYS_SOFTWARE), Some("1"));
        assert!(plan.applied.contains(&EGL_VENDOR_FILES));
    }
}

#[test]
fn lavapipe_without_mesa_egl_hides_hardware_gl() {
    let mut env = Env::with(&[(RENDERER_ENV, "lavapipe")]);
    let plan = apply(&inputs(None, None), &mut env, &lavapipe_only());
    assert_eq!(plan.renderer, Renderer::Lavapipe);
    assert!(plan.warnings.is_empty());
    assert_eq!(env.value(EGL_VENDOR_FILES), Some("/dev/null"));
    assert_eq!(
        plan.applied,
        [
            VK_DRIVER_FILES,
            VK_ICD_FILENAMES,
            EGL_VENDOR_FILES,
            LIBGL_ALWAYS_SOFTWARE
        ]
    );
    // Children get the user's (unset) GL environment back.
    assert!(originals(&plan).contains(&(EGL_VENDOR_FILES, None)));
}

#[test]
fn a_forced_lavapipe_fallback_replaces_an_exported_gl_vendor() {
    let mut env = Env::with(&[
        (FALLBACK_ATTEMPT_ENV, "lavapipe"),
        (
            EGL_VENDOR_FILES,
            "/usr/share/glvnd/egl_vendor.d/10_nvidia.json",
        ),
    ]);
    let plan = apply(&inputs(None, None), &mut env, &lavapipe_only());
    assert_eq!(plan.renderer, Renderer::Lavapipe);
    assert_eq!(env.value(EGL_VENDOR_FILES), Some("/dev/null"));
    assert!(plan.kept_explicit.is_empty());
}
