//! Profile data models — structs, enums, serde shapes, and the core `GameProfile` type.

mod env_keys;
mod extra;
mod game_meta;
mod gamescope;
mod hooks;
mod launch;
mod legacy;
mod local_override;
mod mangohud;
mod profile;
mod resolve;
mod runtime;
mod trainer;

#[cfg(test)]
mod tests;

pub(crate) use env_keys::deserialize_trimmed_env_keys;
pub(crate) use game_meta::InjectionNormalizePolicy;
pub use game_meta::{
    GameSection, InjectionFallback, InjectionMethod, InjectionSection, InjectionStage,
    LauncherSection, LoadedDllHook, SteamSection,
};
pub use gamescope::{GamescopeConfig, GamescopeFilter};
pub use hooks::{HookStage, LaunchHook};
pub use launch::{
    CollectionDefaultsSection, LaunchCommandArgumentsSection, LaunchOptimizationsSection,
    LaunchSection,
};
pub use legacy::LegacyProfileData;
pub use local_override::{
    LocalOverrideGameSection, LocalOverrideRuntimeSection, LocalOverrideSection,
    LocalOverrideSteamSection, LocalOverrideTrainerSection,
};
pub use mangohud::{MangoHudConfig, MangoHudPosition};
pub use profile::GameProfile;
pub use resolve::{
    resolve_art_app_id, resolve_display_art_app_id, resolve_launch_method,
    resolve_trainer_launch_method, validate_steam_app_id,
};
pub use runtime::RuntimeSection;
pub use trainer::{TrainerLoadingMode, TrainerSection};
