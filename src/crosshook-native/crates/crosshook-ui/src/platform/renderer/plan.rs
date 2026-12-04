//! Resolves the renderer request and applies it to the process environment.
//!
//! Precedence, highest first: an internal fallback relaunch, `--renderer`,
//! `CROSSHOOK_RENDERER`, `[ui].renderer`, then `auto`. Inside the chosen
//! mapping, a loader variable the user already exported wins over the
//! mapping (except on a fallback relaunch, which must force a CPU adapter).
//! An invalid value at the winning level logs a warning and means `auto`.
//!
//! The variables stay on this process. [`RendererPlan::originals`] keeps the
//! user's value of each one it changed, so `bridge` can hand children (games,
//! trainers, jobs, the relaunch and Classic) the user's environment back
//! (YAN-2521).

use std::ffi::OsString;

use super::loader::{self, FileProbe, VK_DRIVER_FILES, VK_ICD_FILENAMES, ZED_DEVICE_ID};
use super::select::{select_renderer, CrashState, DecisionReason, GpuFacts};
use super::{Renderer, RequestSource};
use crosshook_widgets::text::one_line;

/// The Vulkan loader's driver-list variables, overridden as one group.
const VULKAN_KEYS: [&str; 2] = [VK_DRIVER_FILES, VK_ICD_FILENAMES];

/// Longest fallback reason kept from the environment.
const FALLBACK_REASON_MAX: usize = 240;

/// User-facing override variable.
pub const RENDERER_ENV: &str = "CROSSHOOK_RENDERER";
/// Internal: the renderer a fallback relaunch must use. Removed on read.
pub const FALLBACK_ATTEMPT_ENV: &str = "CROSSHOOK_RENDERER_FALLBACK";
/// Internal: why the previous attempt failed. Removed on read.
pub const FALLBACK_REASON_ENV: &str = "CROSSHOOK_RENDERER_FALLBACK_REASON";
/// Internal: `1` when the fallback chain started from `auto`, so the crash
/// breaker may follow it; anything else means a forced renderer. Removed on
/// read.
pub const FALLBACK_AUTO_ENV: &str = "CROSSHOOK_RENDERER_FALLBACK_AUTO";

/// Process-environment access the plan needs; `bridge` adapts Phase A's
/// guarded `PreRuntimeEnv` to it.
pub trait EnvAccess {
    /// Reads a variable.
    fn get(&self, key: &str) -> Option<OsString>;
    /// Sets a variable.
    fn set(&mut self, key: &str, value: &str);
    /// Removes a variable.
    fn remove(&mut self, key: &str);
}

/// The request inputs that do not come from the environment.
#[derive(Debug, Clone, Default)]
pub struct RendererInputs {
    /// `--renderer` value, if given.
    pub flag: Option<String>,
    /// `[ui].renderer` as persisted (already validated by core; `None` when
    /// settings could not be read).
    pub settings: Option<String>,
    /// `[ui].gpu_device`, normalized (`0x` + four hex digits).
    pub gpu_device: Option<String>,
    /// The GPU environment probe, taken before any loader variable changed.
    pub gpu: GpuFacts,
    /// What the crash-loop breaker found.
    pub crash: CrashState,
}

/// What Phase A decided and did. Logged once logging exists and kept for
/// diagnostics export (M1-53).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RendererPlan {
    /// The renderer this process runs with.
    pub renderer: Renderer,
    /// The ordinary request before any startup fallback.
    pub requested: Renderer,
    /// Where the ordinary request came from.
    pub request_source: RequestSource,
    /// Where the request came from.
    pub source: RequestSource,
    /// Why `renderer` was chosen (M5-03's `auto` decision).
    pub reason: DecisionReason,
    /// The GPU environment probe the decision read.
    pub gpu: GpuFacts,
    /// The renderer toast already shown in this login session (its key), read
    /// once bootstrap succeeded.
    pub notice_shown: Option<String>,
    /// The renderer a fallback relaunch was launched for. It differs from
    /// `renderer` when that driver turned out unavailable (then `auto`).
    pub attempted: Option<Renderer>,
    /// Why the previous attempt failed, on a fallback relaunch.
    pub fallback_reason: Option<String>,
    /// Loader variables this process set.
    pub applied: Vec<&'static str>,
    /// The user's value (`None`: unset) of every loader variable this process
    /// set or removed, from before the change. Children get these back.
    pub originals: Vec<(&'static str, Option<OsString>)>,
    /// Loader variables left as the user exported them.
    pub kept_explicit: Vec<&'static str>,
    /// Problems to log as warnings (invalid values, missing drivers).
    pub warnings: Vec<String>,
}

/// Resolves the request and applies its loader mapping through `env`.
pub fn apply(
    inputs: &RendererInputs,
    env: &mut impl EnvAccess,
    probe: &impl FileProbe,
) -> RendererPlan {
    let mut warnings = Vec::new();
    let attempt = take(env, FALLBACK_ATTEMPT_ENV);
    let fallback_reason = take(env, FALLBACK_REASON_ENV);
    let fallback_from_auto = take(env, FALLBACK_AUTO_ENV).is_some_and(|v| v == "1");
    let forced = attempt
        .as_deref()
        .and_then(|v| v.to_str())
        .and_then(Renderer::parse);
    if attempt.is_some() && forced.is_none() {
        warnings.push("ignoring an invalid internal renderer fallback marker".to_owned());
    }
    let attempted = forced;
    let (requested, request_source) = resolve_request(inputs, env, &mut warnings);
    let (attempt, source) = match forced {
        Some(renderer) => (renderer, RequestSource::Fallback),
        None => (requested, request_source),
    };
    let forced = forced.is_some();
    let data_dirs = env
        .get("XDG_DATA_DIRS")
        .map(|v| v.to_string_lossy().into_owned());
    let decision = select_renderer(
        attempt,
        source,
        fallback_from_auto,
        &inputs.gpu,
        inputs.crash,
        |cpu| loader::loader_env(cpu, data_dirs.as_deref(), probe).is_ok(),
    );
    let mut renderer = decision.renderer;
    let pairs = match loader::loader_env(renderer, data_dirs.as_deref(), probe) {
        Ok(pairs) => pairs,
        Err(unavailable) => {
            warnings.push(format!(
                "renderer {} is unavailable ({}); using auto",
                unavailable.renderer, unavailable.reason
            ));
            renderer = Renderer::Auto;
            Vec::new()
        }
    };
    let mut changes = Changes::default();
    let mut kept_explicit = Vec::new();
    // The Vulkan loader prefers VK_DRIVER_FILES over VK_ICD_FILENAMES, so an
    // exported value in either one keeps both untouched.
    let vulkan_exported = VULKAN_KEYS.iter().any(|key| env.get(key).is_some());
    for (key, value) in pairs {
        let exported = if VULKAN_KEYS.contains(&key) {
            vulkan_exported
        } else {
            env.get(key).is_some()
        };
        if !forced && exported {
            if env.get(key).is_some() {
                kept_explicit.push(key);
            }
        } else {
            changes.set(env, key, &value);
        }
    }
    if forced && env.get(ZED_DEVICE_ID).is_some() {
        // A GPU preference must not steer the forced CPU attempt.
        changes.remove(env, ZED_DEVICE_ID);
    }
    if let Some(device) = inputs.gpu_device.as_deref().filter(|_| !renderer.is_cpu()) {
        if env.get(ZED_DEVICE_ID).is_some() {
            kept_explicit.push(ZED_DEVICE_ID);
        } else {
            changes.set(env, ZED_DEVICE_ID, device);
        }
    }
    let Changes { applied, originals } = changes;
    RendererPlan {
        renderer,
        requested,
        request_source,
        source,
        reason: decision.reason,
        gpu: inputs.gpu.clone(),
        notice_shown: None,
        attempted,
        fallback_reason: fallback_reason
            .map(|r| one_line(&r.to_string_lossy(), FALLBACK_REASON_MAX)),
        applied,
        originals,
        kept_explicit,
        warnings,
    }
}

/// The loader variables `apply` changed, with the user's value of each from
/// before its first change.
#[derive(Default)]
struct Changes {
    applied: Vec<&'static str>,
    originals: Vec<(&'static str, Option<OsString>)>,
}

impl Changes {
    fn set(&mut self, env: &mut impl EnvAccess, key: &'static str, value: &str) {
        self.remember(env, key);
        env.set(key, value);
        self.applied.push(key);
    }

    fn remove(&mut self, env: &mut impl EnvAccess, key: &'static str) {
        self.remember(env, key);
        env.remove(key);
    }

    fn remember(&mut self, env: &impl EnvAccess, key: &'static str) {
        if !self.originals.iter().any(|(known, _)| *known == key) {
            self.originals.push((key, env.get(key)));
        }
    }
}

fn resolve_request(
    inputs: &RendererInputs,
    env: &impl EnvAccess,
    warnings: &mut Vec<String>,
) -> (Renderer, RequestSource) {
    let env_value = env
        .get(RENDERER_ENV)
        .map(|v| v.to_string_lossy().into_owned())
        .filter(|v| !v.is_empty());
    let (raw, source) = match (&inputs.flag, env_value, &inputs.settings) {
        (Some(flag), _, _) => (flag.clone(), RequestSource::Flag),
        (None, Some(value), _) => (value, RequestSource::Env),
        (None, None, Some(value)) => (value.clone(), RequestSource::Settings),
        (None, None, None) => return (Renderer::Auto, RequestSource::Default),
    };
    match Renderer::parse(&raw) {
        Some(renderer) => (renderer, source),
        None => {
            warnings.push(format!(
                "invalid renderer from {} (expected one of {}); using auto",
                source.as_str(),
                Renderer::ALL.map(Renderer::as_str).join(", ")
            ));
            (Renderer::Auto, source)
        }
    }
}

fn take(env: &mut impl EnvAccess, key: &str) -> Option<OsString> {
    let value = env.get(key);
    if value.is_some() {
        env.remove(key);
    }
    value
}

#[cfg(test)]
mod tests;
