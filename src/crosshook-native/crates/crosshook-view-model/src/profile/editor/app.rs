//! Conversions between [`ProfileDraft`] and `crosshook_core::profile::GameProfile`
//! (`app` feature).
//!
//! [`ProfileDraft::from_profile`] reads the editor values from a profile
//! loaded the way Classic's `profile_load` + `normalizeProfileForEdit` does.
//! [`apply_draft`] writes back **only the fields that changed** against the
//! draft read from the same base, the way Classic's `onUpdateProfile` only
//! touches what the user edited. Everything else in the base (launch
//! optimizations, hooks, injection, gamescope details, values the editor
//! shows differently such as a blank `trainer_type`) is kept byte for byte;
//! `ProfileWriter::save` then normalizes, so native and Classic saves of the
//! same edits write the same TOML.

use crosshook_core::offline::TrainerTypeEntry;
use crosshook_core::profile::{resolve_launch_method, GameProfile};
use crosshook_core::protonup::{
    ProtonUpMatchStatus as CoreMatchStatus, ProtonUpSuggestion as CoreSuggestion,
};
use crosshook_core::settings::UmuPreference as CoreUmu;
use crosshook_core::steam::{ProtonInstall, SteamAutoPopulateFieldState, SteamAutoPopulateResult};
use crosshook_core::steam_metadata::{
    SteamAppDetails as CoreAppDetails, SteamGenre as CoreGenre,
    SteamMetadataLookupResult as CoreLookupResult, SteamMetadataLookupState as CoreLookupState,
};

use super::autopopulate::{AutoPopulateResult, Discovery, DiscoveryState};
use super::fields::{launch_method_id, ProfileField, ALL_FIELDS};
use super::hints::{
    ProtonMatchStatus, ProtonSuggestion, SteamAppDetails, SteamGenre, SteamMetadataLookupResult,
    SteamMetadataLookupState,
};
use super::sections::trainer::UNKNOWN_TRAINER_TYPE;
use super::sections::{
    IdentityDraft, MediaDraft, RuntimeDraft, TrainerDraft, TrainerLoadingMode, UmuPreference,
};
use super::state::{ProfileDraft, ProtonInstallOption, TrainerTypeOption};
use crate::form::FormModel;
use crate::launch::LaunchMethod;

impl From<CoreUmu> for UmuPreference {
    fn from(value: CoreUmu) -> Self {
        match value {
            CoreUmu::Auto => Self::Auto,
            CoreUmu::Umu => Self::Umu,
            CoreUmu::Proton => Self::Proton,
        }
    }
}

impl From<UmuPreference> for CoreUmu {
    fn from(value: UmuPreference) -> Self {
        match value {
            UmuPreference::Auto => Self::Auto,
            UmuPreference::Umu => Self::Umu,
            UmuPreference::Proton => Self::Proton,
        }
    }
}

fn loading_mode(mode: crosshook_core::profile::TrainerLoadingMode) -> TrainerLoadingMode {
    use crosshook_core::profile::TrainerLoadingMode as Core;
    match mode {
        Core::SourceDirectory => TrainerLoadingMode::SourceDirectory,
        Core::CopyToPrefix => TrainerLoadingMode::CopyToPrefix,
    }
}

fn core_loading_mode(mode: TrainerLoadingMode) -> crosshook_core::profile::TrainerLoadingMode {
    use crosshook_core::profile::TrainerLoadingMode as Core;
    match mode {
        TrainerLoadingMode::SourceDirectory => Core::SourceDirectory,
        TrainerLoadingMode::CopyToPrefix => Core::CopyToPrefix,
    }
}

fn launch_method(profile: &GameProfile) -> LaunchMethod {
    match resolve_launch_method(profile) {
        "steam_applaunch" => LaunchMethod::SteamApplaunch,
        "proton_run" => LaunchMethod::ProtonRun,
        _ => LaunchMethod::Native,
    }
}

impl ProfileDraft {
    /// The editor values of `profile` saved as `name` (`""` for a new one).
    pub fn from_profile(profile: &GameProfile, name: &str) -> Self {
        let launch = &profile.launch;
        let shown_gamescope = launch.resolved_trainer_gamescope();
        Self {
            identity: IdentityDraft {
                name: name.to_owned(),
                game_name: profile.game.name.clone(),
                executable_path: profile.game.executable_path.clone(),
            },
            runtime: RuntimeDraft {
                launch_method: launch_method(profile),
                steam_app_id: profile.steam.app_id.clone(),
                steam_compatdata_path: profile.steam.compatdata_path.clone(),
                launcher_display_name: profile.steam.launcher.display_name.clone(),
                steam_proton_path: profile.steam.proton_path.clone(),
                prefix_path: profile.runtime.prefix_path.clone(),
                runtime_steam_app_id: profile.runtime.steam_app_id.clone(),
                umu_store: profile.runtime.umu_store.clone(),
                umu_codename: profile.runtime.umu_codename.clone(),
                working_directory: profile.runtime.working_directory.clone(),
                umu_preference: profile.runtime.umu_preference.map(Into::into),
                runtime_proton_path: profile.runtime.proton_path.clone(),
                umu_game_id: profile.runtime.umu_game_id.clone(),
            },
            trainer: TrainerDraft {
                path: profile.trainer.path.clone(),
                trainer_type: match profile.trainer.trainer_type.trim() {
                    "" => UNKNOWN_TRAINER_TYPE.to_owned(),
                    id => id.to_owned(),
                },
                loading_mode: loading_mode(profile.trainer.loading_mode),
                required_protontricks: profile.trainer.required_protontricks.clone(),
                network_isolation: launch.network_isolation,
                gamescope_enabled: shown_gamescope.enabled,
                gamescope_from_game: !launch.trainer_gamescope.enabled && launch.gamescope.enabled,
            },
            media: MediaDraft {
                cover_art_path: profile.game.custom_cover_art_path.clone(),
                portrait_art_path: profile.game.custom_portrait_art_path.clone(),
                background_art_path: profile.game.custom_background_art_path.clone(),
                launcher_icon_path: profile.steam.launcher.icon_path.clone(),
            },
        }
    }
}

/// `base` with the fields of `draft` that differ from `base`'s own draft
/// written onto it. The profile name is not part of the profile and is
/// ignored.
pub fn apply_draft(base: &GameProfile, draft: &ProfileDraft) -> GameProfile {
    apply_draft_onto(base, base, draft)
}

/// `target` with the fields of `draft` that differ from `base`'s own draft
/// written onto it: the user's edits replayed on another copy of the
/// profile. An autosave that keeps local edits over a newer file on disk
/// passes that file as `target`, so the other side's changes to fields the
/// user did not edit survive. The profile name is ignored.
pub fn apply_draft_onto(
    target: &GameProfile,
    base: &GameProfile,
    draft: &ProfileDraft,
) -> GameProfile {
    let original = ProfileDraft::from_profile(base, &draft.identity.name);
    let mut profile = target.clone();
    for &field in ALL_FIELDS {
        if field != ProfileField::ProfileName && original.field_changed(draft, field) {
            write_field(&mut profile, draft, field);
        }
    }
    profile
}

fn write_field(profile: &mut GameProfile, draft: &ProfileDraft, field: ProfileField) {
    use ProfileField as F;
    let (r, t, m) = (&draft.runtime, &draft.trainer, &draft.media);
    match field {
        F::ProfileName => {}
        F::GameName => profile.game.name.clone_from(&draft.identity.game_name),
        F::ExecutablePath => profile
            .game
            .executable_path
            .clone_from(&draft.identity.executable_path),
        F::LaunchMethod => {
            profile.launch.method = launch_method_id(r.launch_method).to_owned();
            // RunnerMethodSection sets both together.
            profile.steam.enabled = r.launch_method == LaunchMethod::SteamApplaunch;
        }
        F::SteamAppId => profile.steam.app_id.clone_from(&r.steam_app_id),
        F::SteamCompatdataPath => profile
            .steam
            .compatdata_path
            .clone_from(&r.steam_compatdata_path),
        F::LauncherDisplayName => profile
            .steam
            .launcher
            .display_name
            .clone_from(&r.launcher_display_name),
        F::SteamProtonPath => profile.steam.proton_path.clone_from(&r.steam_proton_path),
        F::RuntimePrefixPath => profile.runtime.prefix_path.clone_from(&r.prefix_path),
        F::RuntimeSteamAppId => profile
            .runtime
            .steam_app_id
            .clone_from(&r.runtime_steam_app_id),
        F::UmuStore => profile.runtime.umu_store.clone_from(&r.umu_store),
        F::UmuCodename => profile.runtime.umu_codename.clone_from(&r.umu_codename),
        F::WorkingDirectory => profile
            .runtime
            .working_directory
            .clone_from(&r.working_directory),
        F::UmuPreference => profile.runtime.umu_preference = r.umu_preference.map(Into::into),
        F::RuntimeProtonPath => profile
            .runtime
            .proton_path
            .clone_from(&r.runtime_proton_path),
        F::TrainerPath => profile.trainer.path.clone_from(&t.path),
        F::TrainerType => profile.trainer.trainer_type.clone_from(&t.trainer_type),
        F::TrainerLoadingMode => profile.trainer.loading_mode = core_loading_mode(t.loading_mode),
        F::PrefixDependencies => profile
            .trainer
            .required_protontricks
            .clone_from(&t.required_protontricks),
        F::NetworkIsolation => profile.launch.network_isolation = t.network_isolation,
        F::TrainerGamescope => {
            // The panel edits the config it shows (Classic
            // `resolveTrainerGamescopeForDisplay`), so the whole shown
            // config becomes the trainer's own.
            let mut config = profile.launch.resolved_trainer_gamescope();
            config.enabled = t.gamescope_enabled;
            profile.launch.trainer_gamescope = config;
        }
        F::CoverArtPath => profile
            .game
            .custom_cover_art_path
            .clone_from(&m.cover_art_path),
        F::PortraitArtPath => profile
            .game
            .custom_portrait_art_path
            .clone_from(&m.portrait_art_path),
        F::BackgroundArtPath => profile
            .game
            .custom_background_art_path
            .clone_from(&m.background_art_path),
        F::LauncherIconPath => profile
            .steam
            .launcher
            .icon_path
            .clone_from(&m.launcher_icon_path),
    }
}

/// Classic `createEmptyProfile` as a `GameProfile`: the defaults with
/// `launch.method = "proton_run"`.
pub fn empty_profile() -> GameProfile {
    let mut profile = GameProfile::default();
    profile.launch.method = launch_method_id(LaunchMethod::ProtonRun).to_owned();
    profile
}

impl From<&ProtonInstall> for ProtonInstallOption {
    fn from(install: &ProtonInstall) -> Self {
        Self {
            name: install.name.clone(),
            path: install.path.to_string_lossy().into_owned(),
            is_official: install.is_official,
        }
    }
}

impl From<&TrainerTypeEntry> for TrainerTypeOption {
    fn from(entry: &TrainerTypeEntry) -> Self {
        Self {
            id: entry.id.clone(),
            display_name: entry.display_name.clone(),
            requires_network: entry.requires_network,
        }
    }
}

fn discovery(state: SteamAutoPopulateFieldState, value: String) -> Discovery {
    Discovery {
        state: match state {
            SteamAutoPopulateFieldState::NotFound => DiscoveryState::NotFound,
            SteamAutoPopulateFieldState::Found => DiscoveryState::Found,
            SteamAutoPopulateFieldState::Ambiguous => DiscoveryState::Ambiguous,
        },
        value,
    }
}

impl From<SteamAutoPopulateResult> for AutoPopulateResult {
    fn from(result: SteamAutoPopulateResult) -> Self {
        Self {
            app_id: discovery(result.app_id_state, result.app_id),
            compatdata_path: discovery(
                result.compatdata_state,
                result.compatdata_path.to_string_lossy().into_owned(),
            ),
            proton_path: discovery(
                result.proton_state,
                result.proton_path.to_string_lossy().into_owned(),
            ),
            diagnostics: result.diagnostics,
            manual_hints: result.manual_hints,
        }
    }
}

// Hints (YAN-2690). The umu coverage answer converts through the launch
// module's `From<CoreCsvCoverage> for CsvCoverage`. Every enum match is
// exhaustive on purpose: a new core variant must fail to compile here.

impl From<CoreLookupState> for SteamMetadataLookupState {
    fn from(state: CoreLookupState) -> Self {
        match state {
            CoreLookupState::Idle => Self::Idle,
            CoreLookupState::Ready => Self::Ready,
            CoreLookupState::Stale => Self::Stale,
            CoreLookupState::Unavailable => Self::Unavailable,
        }
    }
}

impl From<CoreGenre> for SteamGenre {
    fn from(genre: CoreGenre) -> Self {
        Self {
            id: genre.id,
            description: genre.description,
        }
    }
}

impl From<CoreAppDetails> for SteamAppDetails {
    fn from(details: CoreAppDetails) -> Self {
        Self {
            name: details.name,
            short_description: details.short_description,
            header_image: details.header_image,
            genres: details.genres.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<CoreLookupResult> for SteamMetadataLookupResult {
    fn from(result: CoreLookupResult) -> Self {
        Self {
            app_id: result.app_id,
            state: result.state.into(),
            app_details: result.app_details.map(Into::into),
            from_cache: result.from_cache,
            is_stale: result.is_stale,
        }
    }
}

impl From<CoreMatchStatus> for ProtonMatchStatus {
    fn from(status: CoreMatchStatus) -> Self {
        match status {
            CoreMatchStatus::Matched => Self::Matched,
            CoreMatchStatus::Missing => Self::Missing,
            CoreMatchStatus::Unknown => Self::Unknown,
        }
    }
}

impl From<CoreSuggestion> for ProtonSuggestion {
    fn from(suggestion: CoreSuggestion) -> Self {
        Self {
            status: suggestion.status.into(),
            community_version: suggestion.community_version,
            matched_install_name: suggestion.matched_install_name,
            recommended_version: suggestion.recommended_version,
        }
    }
}

#[cfg(test)]
mod tests;
