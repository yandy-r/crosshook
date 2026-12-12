//! Hero Detail view-model: tab ids, visibility and default tab, the
//! hero-image precedence ([`model`]), and the screen state with its loads and
//! per-game tab memory ([`detail`]).
//!
//! Parity oracle: React `hero-detail-model.ts`, `AppShell.tsx` (tab
//! fallback) and `GameDetail.tsx`. Runtime-only.
//!
//! ```
//! use crosshook_view_model::hero::HeroTab;
//! use crosshook_view_model::launch::LaunchMethod;
//!
//! assert_eq!(HeroTab::from_id("launch-options"), Some(HeroTab::LaunchOptions));
//! assert_eq!(HeroTab::resolve(Some("bogus"), LaunchMethod::Native, false), HeroTab::Overview);
//! ```

#[cfg(feature = "app")]
mod app;
pub mod detail;
pub mod model;
pub mod trainer;

pub use detail::{
    HealthIssueLine, HealthLevel, HeroDetailViewModel, HeroEffect, HeroHealth, HeroIntent,
    HeroProfile, Load, OfflineReadiness, StoreMetadata, TabRequest, TabStep, HEALTH_ISSUES_SHOWN,
};
pub use model::{
    display_path, resolve_hero_image, visible_tabs, HeroImage, HeroImageInputs, HeroTab,
    ImageSource,
};
pub use trainer::{
    clamp_timeout, format_time, InjectionConfig, InjectionFallback, InjectionLevel,
    InjectionMethod, InjectionRow, InjectionSource, InjectionStage, LoadedDllHook, TailScope,
    TrainerDraft, TrainerTail, DLL_PICKER, MAX_TAIL_ROWS,
};
