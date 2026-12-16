use super::super::community_schema::{
    CommunityProfileManifest, CommunityProfileMetadata, CompatibilityRating,
};
use super::super::{CustomEnvIssue, GameProfile};
use super::error::CommunityExchangeError;
use crate::metadata::hash_trainer_file;
use crate::offline::normalize_sha256_hex;
use crate::profile::naming::slugify_profile_name;
use crate::steam::proton::resolve_proton_path;
use crate::steam::{
    attempt_auto_populate, discover_steam_root_candidates, SteamAutoPopulateFieldState,
    SteamAutoPopulateRequest,
};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// Clears filesystem-specific paths from a profile so a community JSON manifest does not embed
/// the exporter's machine layout. Non-path hints (game name, Steam app id, launch method, etc.)
/// are preserved.
///
/// **Denylist invariant**: any new path-bearing field added to `GameProfile` MUST be cleared here.
/// This function is fail-open — new fields silently survive export unless explicitly enumerated.
pub(super) fn sanitize_profile_for_community_export(profile: &GameProfile) -> GameProfile {
    let mut out = profile.portable_profile();
    out.clear_extra();

    // DLL hook declarations may carry local paths and enabled execution intent.
    // Preserve portable identity/display metadata, but never export a machine-local
    // DLL path or an enabled hook declaration.
    for hook in &mut out.injection.loaded_hooks {
        hook.path.clear();
        hook.enabled = false;
    }
    out.injection.dll_paths.clear();
    out.injection.inject_on_launch.clear();
    out.steam.launcher.icon_path.clear();
    out.runtime.proton_path.clear();
    out.runtime.working_directory.clear();

    // Guard against local file paths leaking through the base game section.
    // portable_profile() already clears known machine-local local_override fields (unknown
    // extras are preserved), but these
    // explicit clears ensure no machine-local art path survives export even if a path was
    // written directly into the base section.
    out.game.custom_cover_art_path.clear();
    out.game.custom_portrait_art_path.clear();
    out.game.custom_background_art_path.clear();

    // Hook paths are machine-local execution vectors — strip entirely on export.
    // (Denylist invariant: see note above.)
    out.pre_launch_hooks.clear();
    out.post_exit_hooks.clear();

    // A profile may keep a reserved or invalid env entry it stored before the
    // write gate existed; the import gate rejects such a manifest, so the
    // export leaves those entries out to stay importable (YAN-1581).
    out.launch
        .custom_env_vars
        .retain(|key, value| CustomEnvIssue::of(key, value).is_none());

    out
}

pub(super) fn hydrate_imported_profile(profile: &GameProfile) -> GameProfile {
    let mut hydrated = profile.effective_profile();
    hydrated.clear_extra();

    // Reconcile hook stage with its container and drop identity-less hooks before
    // any downstream use — JSON manifests are untrusted and may carry a mismatched
    // `stage` or an entry missing its client-minted `id`.
    hydrated.normalize_hooks();

    // Imported profiles must never auto-execute a hook, even after hook runtime lands.
    // Force-disable all hooks regardless of the `enabled` value in the manifest — an
    // attacker-controlled JSON could set `enabled = true` to gain execution on import.
    for hook in hydrated
        .pre_launch_hooks
        .iter_mut()
        .chain(hydrated.post_exit_hooks.iter_mut())
    {
        hook.enabled = false;
    }
    for hook in &mut hydrated.injection.loaded_hooks {
        hook.enabled = false;
    }
    hydrated.injection.inject_on_launch = hydrated
        .injection
        .loaded_hooks
        .iter()
        .map(|hook| hook.enabled)
        .collect();

    let game_path = hydrated.game.executable_path.trim();
    if !game_path.is_empty() {
        let request = SteamAutoPopulateRequest {
            game_path: PathBuf::from(game_path),
            steam_client_install_path: PathBuf::new(),
        };
        let auto = attempt_auto_populate(&request);

        if hydrated.steam.app_id.trim().is_empty()
            && matches!(auto.app_id_state, SteamAutoPopulateFieldState::Found)
            && !auto.app_id.trim().is_empty()
        {
            hydrated.steam.app_id = auto.app_id;
        }

        if hydrated.steam.compatdata_path.trim().is_empty()
            && matches!(auto.compatdata_state, SteamAutoPopulateFieldState::Found)
            && !auto.compatdata_path.as_os_str().is_empty()
        {
            hydrated.steam.compatdata_path = auto.compatdata_path.to_string_lossy().into_owned();
        }

        if hydrated.steam.proton_path.trim().is_empty()
            && matches!(auto.proton_state, SteamAutoPopulateFieldState::Found)
            && !auto.proton_path.as_os_str().is_empty()
        {
            hydrated.steam.proton_path = auto.proton_path.to_string_lossy().into_owned();
        }
    }

    hydrate_from_steam_app_id(&mut hydrated);

    if hydrated.runtime.prefix_path.trim().is_empty()
        && !hydrated.steam.compatdata_path.trim().is_empty()
    {
        hydrated.runtime.prefix_path = hydrated.steam.compatdata_path.clone();
    }

    hydrated
}

fn hydrate_from_steam_app_id(profile: &mut GameProfile) {
    let steam_app_id = profile.steam.app_id.trim().to_string();
    if steam_app_id.is_empty() {
        return;
    }

    let mut diagnostics = Vec::new();
    let steam_roots = discover_steam_root_candidates("", &mut diagnostics);

    if profile.steam.compatdata_path.trim().is_empty() {
        for steam_root in &steam_roots {
            let candidate = steam_root
                .join("steamapps")
                .join("compatdata")
                .join(&steam_app_id);
            if candidate.is_dir() {
                profile.steam.compatdata_path = candidate.to_string_lossy().into_owned();
                break;
            }
        }
    }

    if profile.steam.proton_path.trim().is_empty() {
        let proton = resolve_proton_path(&steam_app_id, &steam_roots, &mut diagnostics);
        if matches!(proton.state, SteamAutoPopulateFieldState::Found)
            && !proton.proton_path.as_os_str().is_empty()
        {
            profile.steam.proton_path = proton.proton_path.to_string_lossy().into_owned();
        }
    }
}

pub(super) fn build_metadata(profile: &GameProfile) -> CommunityProfileMetadata {
    let trainer_sha256 = {
        let p = profile.trainer.path.trim();
        if !p.is_empty() {
            hash_trainer_file(Path::new(p))
        } else {
            None
        }
    }
    .or_else(|| {
        let c = profile.trainer.community_trainer_sha256.trim();
        if c.is_empty() {
            None
        } else {
            normalize_sha256_hex(c)
        }
    });

    CommunityProfileMetadata {
        game_name: profile.game.name.clone(),
        game_version: String::new(),
        trainer_name: derive_display_name(&profile.trainer.path),
        trainer_version: String::new(),
        proton_version: String::new(),
        platform_tags: Vec::new(),
        compatibility_rating: CompatibilityRating::Unknown,
        author: String::new(),
        description: String::new(),
        trainer_sha256,
    }
}

const COMMUNITY_FALLBACK_PROFILE_NAME: &str = "community-profile";

pub(super) fn derive_import_name(manifest: &CommunityProfileManifest, json_path: &Path) -> String {
    let game_name = manifest.metadata.game_name.trim();
    if !game_name.is_empty() {
        return slugify_profile_name(game_name, COMMUNITY_FALLBACK_PROFILE_NAME);
    }

    json_path
        .parent()
        .and_then(|parent| parent.file_name())
        .and_then(|name| name.to_str())
        .map(|name| slugify_profile_name(name, COMMUNITY_FALLBACK_PROFILE_NAME))
        .unwrap_or_else(|| COMMUNITY_FALLBACK_PROFILE_NAME.to_string())
}

fn derive_display_name(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .and_then(|value| value.to_str())
        .map(str::trim)
        .unwrap_or_default()
        .to_string()
}

pub(super) fn write_manifest(
    output_path: &Path,
    manifest: &CommunityProfileManifest,
) -> Result<(), CommunityExchangeError> {
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent).map_err(|error| CommunityExchangeError::Io {
            action: "create the community profile export directory".to_string(),
            path: parent.to_path_buf(),
            message: error.to_string(),
        })?;
    }

    let json = manifest_json(output_path, manifest)?;

    fs::write(output_path, json).map_err(|error| CommunityExchangeError::Io {
        action: "write the community profile JSON".to_string(),
        path: output_path.to_path_buf(),
        message: error.to_string(),
    })?;

    Ok(())
}

/// The pretty JSON text of `manifest` with an explicit `schema_version`, as
/// [`write_manifest`] writes it. `output_path` only labels errors.
pub(super) fn manifest_json(
    output_path: &Path,
    manifest: &CommunityProfileManifest,
) -> Result<String, CommunityExchangeError> {
    let mut value =
        serde_json::to_value(manifest).map_err(|error| CommunityExchangeError::Json {
            path: output_path.to_path_buf(),
            message: error.to_string(),
        })?;

    let Some(object) = value.as_object_mut() else {
        return Err(CommunityExchangeError::InvalidManifest {
            message: "community profile manifest must serialize as a JSON object".to_string(),
        });
    };
    object.insert(
        "schema_version".to_string(),
        Value::from(manifest.schema_version),
    );

    serde_json::to_string_pretty(&value).map_err(|error| CommunityExchangeError::Json {
        path: output_path.to_path_buf(),
        message: error.to_string(),
    })
}
