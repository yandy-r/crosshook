use super::*;
use Renderer::{Auto, Gl, Lavapipe, LlvmpipeGl, Vulkan};

const NVIDIA: &str = "0x10de";
const AMD: &str = "0x1002";

fn gpu(vendors: &[&str], issue: Option<NvidiaExtensionIssue>, env: &[(&str, &str)]) -> GpuFacts {
    GpuFacts {
        nvidia_present: vendors.contains(&NVIDIA),
        non_nvidia_gpu: vendors.iter().any(|v| *v != NVIDIA),
        nvidia_extension: issue,
        env_overrides: env.iter().map(|(k, _)| (*k).to_owned()).collect(),
        report: String::new(),
    }
}

fn missing() -> Option<NvidiaExtensionIssue> {
    Some(NvidiaExtensionIssue {
        description: "the Flatpak NVIDIA GL extension for driver 615.78.08 is not installed"
            .to_owned(),
        wanted_extension: "org.freedesktop.Platform.GL.nvidia-615-78-08".to_owned(),
    })
}

fn mismatch() -> Option<NvidiaExtensionIssue> {
    Some(NvidiaExtensionIssue {
        description:
            "the Flatpak NVIDIA GL extension (nvidia-610-10-01) does not match driver 615.78.08"
                .to_owned(),
        wanted_extension: "org.freedesktop.Platform.GL.nvidia-615-78-08".to_owned(),
    })
}

#[test]
fn a_failed_explicit_gl_request_explains_the_software_retry() {
    let decision = select_renderer(
        Lavapipe,
        RequestSource::Fallback,
        false,
        &GpuFacts::default(),
        CrashState::default(),
        |_| true,
    );
    assert_eq!(decision.renderer, Lavapipe);
    assert!(decision.reason.is_auto_fallback());
    assert!(!decision.reason.crash_breaker_applies());
    assert_eq!(
        decision.reason.describe(),
        "the requested renderer could not open a window"
    );
}

fn crashed(renderer: Renderer) -> CrashState {
    CrashState {
        crashed: Some(renderer),
        session_floor: None,
    }
}

fn floor(renderer: Renderer) -> CrashState {
    CrashState {
        crashed: None,
        session_floor: Some(renderer),
    }
}

fn all_installed(_: Renderer) -> bool {
    true
}

fn decide(
    request: Renderer,
    source: RequestSource,
    gpu: &GpuFacts,
    crash: CrashState,
) -> RendererDecision {
    select_renderer(request, source, true, gpu, crash, all_installed)
}

#[test]
fn decision_table() {
    use RequestSource::{Default, Env, Fallback, Flag, Settings};
    let healthy = gpu(&[AMD], None, &[]);
    let nvidia_only_missing = gpu(&[NVIDIA], missing(), &[]);
    let hybrid_mismatch = gpu(&[AMD, NVIDIA], mismatch(), &[]);
    let nvidia_only_mismatch = gpu(&[NVIDIA], mismatch(), &[]);
    let none = CrashState::default();
    // (request, source, gpu, crash) → (renderer, reason)
    let rows: Vec<(
        Renderer,
        RequestSource,
        &GpuFacts,
        CrashState,
        Renderer,
        DecisionReason,
    )> = vec![
        (
            Auto,
            Default,
            &healthy,
            none,
            Auto,
            DecisionReason::Preferred,
        ),
        (
            Auto,
            Settings,
            &healthy,
            none,
            Auto,
            DecisionReason::Preferred,
        ),
        // A crash steps down one level from whatever ran.
        (
            Auto,
            Default,
            &healthy,
            crashed(Auto),
            Gl,
            DecisionReason::PreviousCrash { crashed: Auto },
        ),
        (
            Auto,
            Default,
            &healthy,
            crashed(Gl),
            Lavapipe,
            DecisionReason::PreviousCrash { crashed: Gl },
        ),
        (
            Auto,
            Default,
            &healthy,
            crashed(Lavapipe),
            LlvmpipeGl,
            DecisionReason::PreviousCrash { crashed: Lavapipe },
        ),
        (
            Auto,
            Default,
            &healthy,
            crashed(LlvmpipeGl),
            LlvmpipeGl,
            DecisionReason::PreviousCrash {
                crashed: LlvmpipeGl,
            },
        ),
        // The session floor holds a fallback across starts.
        (
            Auto,
            Default,
            &healthy,
            floor(Lavapipe),
            Lavapipe,
            DecisionReason::SessionFallback,
        ),
        // NVIDIA extension problems: another GPU renders through Mesa, else lavapipe.
        (
            Auto,
            Default,
            &hybrid_mismatch,
            none,
            Auto,
            DecisionReason::NvidiaExtension(mismatch().unwrap()),
        ),
        (
            Auto,
            Default,
            &nvidia_only_missing,
            none,
            Lavapipe,
            DecisionReason::NvidiaExtension(missing().unwrap()),
        ),
        (
            Auto,
            Default,
            &nvidia_only_mismatch,
            none,
            Lavapipe,
            DecisionReason::NvidiaExtension(mismatch().unwrap()),
        ),
        // The lowest candidate wins; ties keep the crash.
        (
            Auto,
            Default,
            &nvidia_only_missing,
            crashed(Auto),
            Lavapipe,
            DecisionReason::NvidiaExtension(missing().unwrap()),
        ),
        (
            Auto,
            Default,
            &nvidia_only_missing,
            crashed(Lavapipe),
            LlvmpipeGl,
            DecisionReason::PreviousCrash { crashed: Lavapipe },
        ),
        (
            Auto,
            Default,
            &healthy,
            CrashState {
                crashed: Some(Gl),
                session_floor: Some(Lavapipe),
            },
            Lavapipe,
            DecisionReason::PreviousCrash { crashed: Gl },
        ),
        (
            Auto,
            Default,
            &healthy,
            CrashState {
                crashed: Some(Auto),
                session_floor: Some(Lavapipe),
            },
            Lavapipe,
            DecisionReason::SessionFallback,
        ),
        // Explicit requests are never overridden, whatever the probe or the marker says.
        (
            Vulkan,
            Settings,
            &nvidia_only_missing,
            crashed(Vulkan),
            Vulkan,
            DecisionReason::Requested,
        ),
        (
            Gl,
            Flag,
            &healthy,
            crashed(Gl),
            Gl,
            DecisionReason::Requested,
        ),
        (
            LlvmpipeGl,
            Env,
            &healthy,
            none,
            LlvmpipeGl,
            DecisionReason::Requested,
        ),
        // `auto` asked for explicitly is still automatic.
        (
            Auto,
            Env,
            &healthy,
            crashed(Auto),
            Gl,
            DecisionReason::PreviousCrash { crashed: Auto },
        ),
        // The M1-13 relaunch is used as launched.
        (
            Lavapipe,
            Fallback,
            &nvidia_only_missing,
            crashed(Auto),
            Lavapipe,
            DecisionReason::NoWindow { auto: true },
        ),
    ];
    for (i, (request, source, gpu, crash, renderer, reason)) in rows.into_iter().enumerate() {
        assert_eq!(
            decide(request, source, gpu, crash),
            RendererDecision { renderer, reason },
            "row {i}"
        );
    }
}

#[test]
fn exported_steering_variables_keep_auto_out_of_the_way() {
    for var in STEERING_VARS {
        let env = gpu(&[NVIDIA], missing(), &[(var, "1")]);
        assert_eq!(
            decide(Auto, RequestSource::Default, &env, crashed(Auto)),
            RendererDecision {
                renderer: Auto,
                reason: DecisionReason::UserEnvironment {
                    vars: vec![var.to_owned()]
                },
            },
            "{var}"
        );
    }
}

#[test]
fn adapter_pickers_and_variables_gpui_ignores_do_not_count_as_steering() {
    let env = gpu(
        &[AMD],
        None,
        &[
            ("WGPU_BACKEND", "gl"),
            ("ICED_BACKEND", "tiny-skia"),
            ("DRI_PRIME", "1"),
            ("ZED_DEVICE_ID", "0x7550"),
            ("MESA_VK_DEVICE_SELECT", "1002:7550"),
            ("__GLX_VENDOR_LIBRARY_NAME", "mesa"),
        ],
    );
    assert_eq!(
        decide(Auto, RequestSource::Default, &env, CrashState::default()).reason,
        DecisionReason::Preferred
    );
}

#[test]
fn a_missing_cpu_driver_moves_down_the_chain_then_to_auto() {
    let nvidia_only = gpu(&[NVIDIA], missing(), &[]);
    let no_lavapipe = |r: Renderer| r != Lavapipe;
    let decision = select_renderer(
        Auto,
        RequestSource::Default,
        true,
        &nvidia_only,
        CrashState::default(),
        no_lavapipe,
    );
    assert_eq!(decision.renderer, LlvmpipeGl);
    let nothing = |_: Renderer| false;
    let decision = select_renderer(
        Auto,
        RequestSource::Default,
        true,
        &nvidia_only,
        CrashState::default(),
        nothing,
    );
    assert_eq!(decision.renderer, Auto);
    assert!(matches!(
        decision.reason,
        DecisionReason::NvidiaExtension(_)
    ));
}

#[test]
fn reasons_classify_the_toast_and_the_breaker() {
    let fallbacks = [
        DecisionReason::NoWindow { auto: true },
        DecisionReason::PreviousCrash { crashed: Auto },
        DecisionReason::SessionFallback,
        DecisionReason::NvidiaExtension(missing().unwrap()),
    ];
    for reason in &fallbacks {
        assert!(
            reason.is_auto_fallback() && reason.crash_breaker_applies(),
            "{reason:?}"
        );
    }
    assert!(!DecisionReason::Preferred.is_auto_fallback());
    assert!(DecisionReason::Preferred.crash_breaker_applies());
    let forced_relaunch = DecisionReason::NoWindow { auto: false };
    assert!(forced_relaunch.is_auto_fallback() && !forced_relaunch.crash_breaker_applies());
    assert_eq!(
        select_renderer(
            Lavapipe,
            RequestSource::Fallback,
            false,
            &GpuFacts::default(),
            crashed(Auto),
            all_installed
        )
        .reason,
        forced_relaunch
    );
    let user = DecisionReason::UserEnvironment {
        vars: vec!["VK_ICD_FILENAMES".into()],
    };
    for reason in [DecisionReason::Requested, user] {
        assert!(!reason.is_auto_fallback() && !reason.crash_breaker_applies());
        assert!(!reason.describe().is_empty());
    }
    assert!(DecisionReason::PreviousCrash { crashed: Gl }
        .describe()
        .contains("gl renderer"));
}
