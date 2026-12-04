//! The `auto` renderer decision (M5-03), on top of the M1-13 request
//! precedence and no-window fallback.
//!
//! Pure: the GPU environment probe, the crash-marker state and the driver
//! availability arrive as inputs, so every rule is a table test. gpui always
//! renders through wgpu and has no CPU renderer of its own, so "falling back"
//! means steering the Vulkan/EGL loaders one level down the ladder
//! (GPU Vulkan → GPU GL → lavapipe → llvmpipe-GL, see [`Renderer::level`]).
//!
//! Rules, in order:
//!
//! 1. A renderer the user asked for (`--renderer`, `CROSSHOOK_RENDERER`, a
//!    non-`auto` `[ui].renderer`) is used as is, and so is the M1-13
//!    no-window relaunch. Neither is ever overridden here.
//! 2. When the user exported a loader variable (`VK_ICD_FILENAMES`,
//!    `__EGL_VENDOR_LIBRARY_FILENAMES`, …), `auto` stays out of the way: those
//!    variables already pick the driver. Adapter pickers such as `DRI_PRIME`
//!    or `ZED_DEVICE_ID` are honoured as exported and do not stop `auto`.
//! 3. Otherwise the lowest of these wins (the one furthest down the ladder):
//!    * the previous start crashed on renderer *R* before it was healthy:
//!      one level below *R*;
//!    * an earlier start in this login session already fell back to *F*: *F*;
//!    * Flatpak's NVIDIA GL extension is missing or does not match the host
//!      driver: `auto` when another GPU (AMD/Intel, through Mesa) can render,
//!      else lavapipe. Without the extension there is no NVIDIA driver in the
//!      sandbox at all, Vulkan or GL, so GPU GL would gain nothing.
//! 4. Nothing wrong: `auto` (gpui's own adapter order: the compositor's GPU
//!    first, FIFO presentation).
//!
//! A CPU renderer whose Mesa driver is missing moves on down the chain; when
//! none is installed the decision keeps its reason and runs `auto`.

use super::{Renderer, RequestSource};

/// Exported loader variables that already pick the driver set. The plan
/// keeps a user's exported value over its own mapping, so a step-down could
/// not take effect while one is set. Adapter pickers (`ZED_DEVICE_ID`,
/// `DRI_PRIME`, `MESA_VK_DEVICE_SELECT`, NVIDIA PRIME offload) are not here:
/// they choose a GPU, not a renderer, and keep working on every level.
pub const STEERING_VARS: [&str; 4] = [
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "__EGL_VENDOR_LIBRARY_FILENAMES",
    "LIBGL_ALWAYS_SOFTWARE",
];

/// What the decision needs from the GPU environment probe
/// (the core `GpuEnvironment`, mapped by `bridge`).
/// Runtime-only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GpuFacts {
    /// The GPU probe found NVIDIA hardware or a loaded NVIDIA driver.
    pub nvidia_present: bool,
    /// A GPU from a vendor other than NVIDIA (AMD, Intel) is present.
    pub non_nvidia_gpu: bool,
    /// Flatpak's NVIDIA GL extension is missing or does not match the driver.
    pub nvidia_extension: Option<NvidiaExtensionIssue>,
    /// The names of the adapter and loader variables the user exported.
    pub env_overrides: Vec<String>,
    /// The probe's report, for logs and the diagnostics export.
    pub report: String,
}

/// A Flatpak NVIDIA GL extension problem, as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NvidiaExtensionIssue {
    /// What is wrong, e.g. "the Flatpak NVIDIA GL extension for driver
    /// 615.78.08 is not installed".
    pub description: String,
    /// The Flathub extension that fixes it.
    pub wanted_extension: String,
}

/// What the crash-loop breaker found at startup. Runtime-only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CrashState {
    /// The renderer of a previous start that ended before it was healthy
    /// (its `renderer-starting` marker was still there).
    pub crashed: Option<Renderer>,
    /// The renderer an earlier start in this login session fell back to.
    pub session_floor: Option<Renderer>,
}

/// Why the renderer was chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecisionReason {
    /// The user asked for this renderer.
    Requested,
    /// The previous attempt opened no window (M1-13 relaunch).
    NoWindow {
        /// Whether the chain started from `auto` (not from a renderer the
        /// user forced), so the crash breaker may treat it as automatic.
        auto: bool,
    },
    /// Exported loader variables pick the drivers.
    UserEnvironment {
        /// The variables that are set.
        vars: Vec<String>,
    },
    /// `auto` found nothing wrong.
    Preferred,
    /// The previous start stopped before the renderer was healthy.
    PreviousCrash {
        /// The renderer it was running.
        crashed: Renderer,
    },
    /// An earlier start in this login session fell back to this level.
    SessionFallback,
    /// Flatpak's NVIDIA GL extension is missing or mismatched.
    NvidiaExtension(NvidiaExtensionIssue),
}

impl DecisionReason {
    /// Whether renderer selection stepped away from the initial path, so
    /// the user should be told why (the toast).
    pub fn is_auto_fallback(&self) -> bool {
        matches!(
            self,
            Self::NoWindow { .. }
                | Self::PreviousCrash { .. }
                | Self::SessionFallback
                | Self::NvidiaExtension(_)
        )
    }

    /// Whether the crash-loop breaker may consult and write its marker:
    /// never for a renderer the user forced, nor for the no-window relaunch
    /// of one.
    pub fn crash_breaker_applies(&self) -> bool {
        !matches!(
            self,
            Self::Requested | Self::UserEnvironment { .. } | Self::NoWindow { auto: false }
        )
    }

    /// One path-free sentence fragment ("because …") for Settings, logs and
    /// the diagnostics export.
    pub fn describe(&self) -> String {
        match self {
            Self::Requested => "you chose it".to_owned(),
            Self::NoWindow { auto: true } => {
                "the previous renderer could not open a window".to_owned()
            }
            Self::NoWindow { auto: false } => {
                "the requested renderer could not open a window".to_owned()
            }
            Self::UserEnvironment { vars } => format!(
                "exported environment variables pick the driver ({})",
                vars.join(", ")
            ),
            Self::Preferred => "it is the preferred GPU path".to_owned(),
            Self::PreviousCrash { crashed } => {
                format!("CrossHook stopped during startup on the {crashed} renderer")
            }
            Self::SessionFallback => {
                "an earlier start in this session needed the fallback".to_owned()
            }
            Self::NvidiaExtension(issue) => issue.description.clone(),
        }
    }
}

/// The renderer to run and why. Runtime-only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RendererDecision {
    /// The renderer this process runs with.
    pub renderer: Renderer,
    /// Why.
    pub reason: DecisionReason,
}

/// Decides the renderer for the resolved `request` from `source`.
/// `fallback_from_auto` tells a no-window relaunch whose chain started from
/// `auto` from one of a forced renderer. `available` says whether a CPU
/// renderer's Mesa driver is installed.
pub fn select_renderer(
    request: Renderer,
    source: RequestSource,
    fallback_from_auto: bool,
    gpu: &GpuFacts,
    crash: CrashState,
    available: impl Fn(Renderer) -> bool,
) -> RendererDecision {
    let decided = |renderer, reason| RendererDecision { renderer, reason };
    if source == RequestSource::Fallback {
        return decided(
            request,
            DecisionReason::NoWindow {
                auto: fallback_from_auto,
            },
        );
    }
    if request != Renderer::Auto {
        return decided(request, DecisionReason::Requested);
    }
    let vars: Vec<String> = gpu
        .env_overrides
        .iter()
        .filter(|key| STEERING_VARS.contains(&key.as_str()))
        .cloned()
        .collect();
    if !vars.is_empty() {
        return decided(Renderer::Auto, DecisionReason::UserEnvironment { vars });
    }
    let candidates = [
        crash.crashed.map(|crashed| {
            (
                crashed.step_down(),
                DecisionReason::PreviousCrash { crashed },
            )
        }),
        crash
            .session_floor
            .map(|floor| (floor, DecisionReason::SessionFallback)),
        gpu.nvidia_extension.as_ref().map(|issue| {
            let renderer = if gpu.non_nvidia_gpu {
                Renderer::Auto
            } else {
                Renderer::Lavapipe
            };
            (renderer, DecisionReason::NvidiaExtension(issue.clone()))
        }),
    ];
    // The first candidate furthest down the ladder wins.
    let chosen = candidates.into_iter().flatten().reduce(|best, next| {
        if next.0.level() > best.0.level() {
            next
        } else {
            best
        }
    });
    match chosen {
        Some((renderer, reason)) => decided(installed_from(renderer, &available), reason),
        None => decided(Renderer::Auto, DecisionReason::Preferred),
    }
}

/// `renderer`, or the next CPU renderer down the chain whose driver is
/// installed, or `auto` when none is.
fn installed_from(renderer: Renderer, available: &impl Fn(Renderer) -> bool) -> Renderer {
    let mut candidate = Some(renderer);
    while let Some(current) = candidate {
        if !current.is_cpu() || available(current) {
            return current;
        }
        candidate = current.next_fallback();
    }
    Renderer::Auto
}

#[cfg(test)]
mod tests;
