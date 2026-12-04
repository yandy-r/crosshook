//! Renderer override, CPU fallback (ADR-0006 condition C3) and the `auto`
//! decision (M5-03).
//!
//! Pure decision logic: what to ask the loaders for, and what to try next
//! when no window opens. `bridge` applies it during Phase A and performs the
//! relaunch.

mod choice;
pub mod loader;
mod notice;
mod plan;
mod select;

pub use choice::{Renderer, RequestSource};
pub use loader::FileProbe;
pub use notice::{renderer_notice, RendererNotice};
pub use plan::{
    apply, EnvAccess, RendererInputs, RendererPlan, FALLBACK_ATTEMPT_ENV, FALLBACK_AUTO_ENV,
    FALLBACK_REASON_ENV, RENDERER_ENV,
};
pub use select::{
    select_renderer, CrashState, DecisionReason, GpuFacts, NvidiaExtensionIssue, RendererDecision,
    STEERING_VARS,
};
