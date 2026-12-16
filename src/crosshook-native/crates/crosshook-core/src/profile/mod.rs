//! Profile data models and profile persistence helpers.

mod collection_exchange;
pub mod collection_schema;
pub mod community_schema;
pub mod config_diff;
pub mod config_semantic_diff;
mod creation_defaults;
mod custom_env;
mod exchange;
mod legacy;
pub mod lutris_import;
mod models;
pub mod mutations;
pub mod naming;
pub mod normalize;
pub mod steam_import;
mod toml_store;

pub use collection_exchange::{
    export_collection_preset_to_toml, preview_collection_preset_import,
    render_collection_preset_toml, CollectionExchangeError, CollectionExportResult,
    CollectionImportPreview, CollectionPresetAmbiguousEntry, CollectionPresetMatchCandidate,
    CollectionPresetMatchedEntry,
};
pub use collection_schema::{
    CollectionPresetManifest, CollectionPresetProfileDescriptor, COLLECTION_PRESET_SCHEMA_VERSION,
};
pub use community_schema::{
    CommunityProfileManifest, CommunityProfileMetadata, CompatibilityRating,
    COMMUNITY_PROFILE_SCHEMA_VERSION,
};
pub use config_diff::{
    cap_diff_output_bytes, compute_unified_diff, UnifiedDiffResult, MAX_DIFF_OUTPUT_BYTES,
};
pub use config_semantic_diff::{
    compute_semantic_diff, SemanticChange, SemanticChangeKind, SemanticDiffResult,
    MAX_SEMANTIC_CHANGES,
};
pub use creation_defaults::apply_profile_creation_defaults_from_settings;
pub use custom_env::{gate_custom_env, CustomEnvIssue};
pub use exchange::{
    community_profile_json, export_community_profile, import_community_profile_contents,
    preview_community_profile_contents, preview_community_profile_import, CommunityExchangeError,
    CommunityExportResult, CommunityImportPreview, CommunityImportResult,
};
pub use legacy::{load, parse as parse_legacy, validate_name};
pub use lutris_import::{
    LutrisImportEntry, LutrisImportEntryResult, LutrisImportError, LutrisImportOutcome,
    LutrisImportPreview, LutrisImportProgress, LutrisImportResult,
};
pub(crate) use models::deserialize_trimmed_env_keys;
pub use models::{
    resolve_art_app_id, resolve_display_art_app_id, resolve_launch_method,
    resolve_trainer_launch_method, validate_steam_app_id, CollectionDefaultsSection, GameProfile,
    GameSection, GamescopeConfig, GamescopeFilter, HookStage, InjectionFallback, InjectionMethod,
    InjectionSection, InjectionStage, LaunchCommandArgumentsSection, LaunchHook,
    LaunchOptimizationsSection, LaunchSection, LauncherSection, LegacyProfileData, LoadedDllHook,
    LocalOverrideGameSection, LocalOverrideRuntimeSection, LocalOverrideSection,
    LocalOverrideSteamSection, LocalOverrideTrainerSection, MangoHudConfig, MangoHudPosition,
    RuntimeSection, SteamSection, TrainerLoadingMode, TrainerSection,
};
pub use normalize::{
    derive_game_name, derive_launcher_display_name, normalize_command_arguments_for_save,
    normalize_launch_optimization_ids, normalize_profile, normalize_profile_for_edit,
    normalize_profile_for_edit_with_catalog, normalize_profile_with_catalog,
    normalize_umu_runtime_hint, strip_automatic_launcher_suffix, AUTOMATIC_LAUNCHER_SUFFIX,
    UMU_RUNTIME_HINT_MAX_LENGTH,
};
pub use toml_store::{
    bundled_optimization_preset_toml_key, profile_to_shareable_toml_with_options,
    DuplicateProfileResult, ProfileStore, ProfileStoreError, ShareableTomlOptions,
};
pub mod health;
pub mod mangohud;
pub use health::{
    HealthCheckSummary, HealthIssue, HealthIssueSeverity, HealthStatus, ProfileHealthReport,
};
pub mod migration;
