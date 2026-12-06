//! The one-time renderer toast (M5-03): after a fallback or when `auto`
//! opens on a CPU adapter, say which renderer runs and why; and when a CPU
//! renderer still opened on a hardware adapter, say that it is not in effect.
//!
//! Pure: the shell shows the text through the central toast system with a
//! "Renderer settings" action. An explicit selection that opens successfully
//! on its first attempt, on the kind of adapter it asked for, gets no toast.

use super::{DecisionReason, NvidiaExtensionIssue, Renderer, RendererPlan};

/// Toast text, path-free.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RendererNotice {
    /// "Using … rendering".
    pub title: String,
    /// "Because …", plus the fix when there is one.
    pub body: String,
    /// What identifies the fallback across starts (renderer and kind of
    /// reason), so the same fallback is announced once per login session
    /// even when its wording changes (a crash, then the session floor).
    pub key: String,
}

/// The toast for `plan`, given whether the adapter gpui opened draws on the
/// CPU (`None` when unknown).
pub fn renderer_notice(
    plan: &RendererPlan,
    software_adapter: Option<bool>,
) -> Option<RendererNotice> {
    if plan.renderer.is_cpu() && software_adapter == Some(false) {
        return Some(hardware_adapter_notice(plan));
    }
    let software = software_adapter.unwrap_or(plan.renderer.is_cpu());
    let reason = match &plan.reason {
        reason if reason.is_auto_fallback() => reason.describe(),
        DecisionReason::Preferred if software => {
            "no hardware GPU adapter could draw the window".to_owned()
        }
        _ => return None,
    };
    let nvidia = matches!(plan.reason, DecisionReason::NvidiaExtension(_));
    let kind = match &plan.reason {
        DecisionReason::NvidiaExtension(_) => "nvidia-extension",
        DecisionReason::Preferred => "no-hardware-adapter",
        _ => "fallback",
    };
    let title = match plan.renderer {
        _ if software => "Using software rendering",
        _ if nvidia => "NVIDIA GPU unavailable; using another GPU",
        Renderer::Gl => "Using OpenGL rendering",
        _ => "Using GPU rendering",
    };
    let mut body = format!("Because {reason}.");
    if let DecisionReason::NvidiaExtension(issue) = &plan.reason {
        body.push(' ');
        body.push_str(&nvidia_fix(issue));
    }
    if software {
        body.push_str(" The interface may feel slower.");
    }
    Some(RendererNotice {
        title: title.to_owned(),
        body,
        key: format!("{}:{kind}", plan.renderer),
    })
}

/// A CPU renderer was set up, but gpui still opened the window on a hardware
/// adapter (YAN-2851): say so instead of letting the request look honoured.
/// An explicit request clears the once-per-session marker, so this repeats
/// on every start until the environment lets the CPU adapter win.
fn hardware_adapter_notice(plan: &RendererPlan) -> RendererNotice {
    let mut body = format!(
        "You asked for {}, but the window opened on a hardware GPU adapter.",
        plan.renderer
    );
    if plan.kept_explicit.is_empty() {
        body.push_str(" Check the renderer log lines for the adapter in use.");
    } else {
        body.push_str(&format!(
            " Your exported {} kept it; unset it to render in software.",
            plan.kept_explicit.join(", ")
        ));
    }
    RendererNotice {
        title: "Software rendering is not in effect".to_owned(),
        body,
        key: format!("{}:hardware-adapter", plan.renderer),
    }
}

fn nvidia_fix(issue: &NvidiaExtensionIssue) -> String {
    format!(
        "Fix: run flatpak update, or install {} from Flathub.",
        issue.wanted_extension
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::renderer::RequestSource;

    fn plan(renderer: Renderer, reason: DecisionReason) -> RendererPlan {
        RendererPlan {
            renderer,
            requested: renderer,
            request_source: RequestSource::Default,
            source: RequestSource::Default,
            reason,
            gpu: Default::default(),
            notice_shown: None,
            attempted: None,
            fallback_reason: None,
            applied: Vec::new(),
            originals: Vec::new(),
            kept_explicit: Vec::new(),
            warnings: Vec::new(),
        }
    }

    fn missing() -> DecisionReason {
        DecisionReason::NvidiaExtension(NvidiaExtensionIssue {
            description: "the Flatpak NVIDIA GL extension for driver 615.78.08 is not installed"
                .to_owned(),
            wanted_extension: "org.freedesktop.Platform.GL.nvidia-615-78-08".to_owned(),
        })
    }

    #[test]
    fn the_preferred_hardware_path_and_forced_renderers_stay_quiet() {
        assert_eq!(
            renderer_notice(
                &plan(Renderer::Auto, DecisionReason::Preferred),
                Some(false)
            ),
            None
        );
        assert_eq!(
            renderer_notice(
                &plan(Renderer::Lavapipe, DecisionReason::Requested),
                Some(true)
            ),
            None
        );
        let user = DecisionReason::UserEnvironment {
            vars: vec!["VK_ICD_FILENAMES".to_owned()],
        };
        assert_eq!(
            renderer_notice(&plan(Renderer::Auto, user), Some(true)),
            None
        );
    }

    #[test]
    fn a_cpu_only_system_explains_software_rendering() {
        let notice =
            renderer_notice(&plan(Renderer::Auto, DecisionReason::Preferred), Some(true)).unwrap();
        assert_eq!(notice.title, "Using software rendering");
        assert!(notice.body.starts_with("Because no hardware GPU adapter"));
    }

    #[test]
    fn the_nvidia_mismatch_names_the_fix() {
        let notice = renderer_notice(&plan(Renderer::Lavapipe, missing()), None).unwrap();
        assert_eq!(notice.title, "Using software rendering");
        assert!(notice.body.contains("flatpak update"));
        assert!(notice
            .body
            .contains("org.freedesktop.Platform.GL.nvidia-615-78-08"));
        // A hybrid system renders on the other GPU and still gets the fix.
        let notice = renderer_notice(&plan(Renderer::Auto, missing()), Some(false)).unwrap();
        assert_eq!(notice.title, "NVIDIA GPU unavailable; using another GPU");
        assert!(notice.body.contains("flatpak update"));
        assert!(!notice.body.contains("slower"));
    }

    #[test]
    fn crash_step_downs_say_what_stopped() {
        let crash = DecisionReason::PreviousCrash {
            crashed: Renderer::Auto,
        };
        let notice = renderer_notice(&plan(Renderer::Gl, crash), Some(false)).unwrap();
        assert_eq!(notice.title, "Using OpenGL rendering");
        assert!(notice.body.contains("stopped during startup"));
        let floor = renderer_notice(
            &plan(Renderer::Gl, DecisionReason::SessionFallback),
            Some(false),
        )
        .unwrap();
        assert_eq!(notice.key, floor.key, "one announcement per fallback");
        let notice = renderer_notice(
            &plan(Renderer::Lavapipe, DecisionReason::NoWindow { auto: true }),
            None,
        )
        .unwrap();
        assert!(notice.body.contains("could not open a window"));
        assert!(notice.body.contains("slower"));
    }

    #[test]
    fn a_cpu_renderer_on_a_hardware_adapter_says_software_is_not_in_effect() {
        let mut lavapipe = plan(Renderer::Lavapipe, DecisionReason::Requested);
        lavapipe.kept_explicit = vec!["__EGL_VENDOR_LIBRARY_FILENAMES"];
        let notice = renderer_notice(&lavapipe, Some(false)).unwrap();
        assert_eq!(notice.title, "Software rendering is not in effect");
        assert!(notice.body.contains("lavapipe"));
        assert!(notice.body.contains("__EGL_VENDOR_LIBRARY_FILENAMES"));
        assert_eq!(notice.key, "lavapipe:hardware-adapter");
        // An unknown adapter or a CPU one stays quiet.
        assert_eq!(renderer_notice(&lavapipe, None), None);
        assert_eq!(renderer_notice(&lavapipe, Some(true)), None);
        // Without an exported variable to blame, the body still explains it.
        let gl = plan(Renderer::LlvmpipeGl, DecisionReason::Requested);
        let notice = renderer_notice(&gl, Some(false)).unwrap();
        assert!(notice.body.contains("llvmpipe-gl"));
        assert!(notice.body.contains("hardware GPU"));
    }
}
