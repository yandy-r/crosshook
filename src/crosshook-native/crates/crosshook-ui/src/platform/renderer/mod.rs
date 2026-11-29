//! Renderer override and CPU fallback (ADR-0006 condition C3).
//!
//! Pure decision logic: what to ask the loaders for, and what to try next
//! when no window opens. `bridge` applies it during Phase A and performs the
//! relaunch.

mod choice;
pub mod loader;
mod plan;

pub use choice::{Renderer, RequestSource};
pub use loader::FileProbe;
pub use plan::{
    apply, relaunch_clears, EnvAccess, RendererInputs, RendererPlan, FALLBACK_ATTEMPT_ENV,
    FALLBACK_REASON_ENV, RENDERER_ENV,
};
