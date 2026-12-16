use super::super::community_schema::CommunityProfileManifest;
use super::super::{gate_custom_env, GameProfile, ProfileStore, ProfileStoreError};
use super::error::CommunityExchangeError;
use super::types::{CommunityImportPreview, CommunityImportResult};
use super::utils::{derive_import_name, hydrate_imported_profile};
use super::validation::{validate_manifest_value, validate_schema_version};
use serde_json::Value;
use std::fs;
use std::path::Path;

/// Highest `-N` suffix tried before an import gives up on finding a free name.
const MAX_UNIQUE_NAME_SUFFIX: u32 = 1000;

/// Imports an already-read community manifest as a new profile in `profiles_dir`;
/// `json_path` names its source.
///
/// The profile is saved under the name derived from the manifest, or under the first free
/// `<name>-2` … `<name>-1000` when that name is taken; an existing profile is never
/// overwritten, also not one another process creates between the name check and the write.
/// [`CommunityImportResult::profile_name`] reports the name actually used.
///
/// Callers contain the read themselves (for example through
/// [`crate::fs_util::PinnedRoot`]) and pass the bytes here, so the importer never
/// reopens the manifest by path.
///
/// # Errors
/// Invalid manifest (also a reserved or invalid `launch.custom_env_vars`
/// entry, see [`gate_custom_env`]), unsupported schema version, every
/// candidate name already taken (`NoFreeName`), or a profile write failure.
pub fn import_community_profile_contents(
    json_path: &Path,
    content: &str,
    profiles_dir: &Path,
) -> Result<CommunityImportResult, CommunityExchangeError> {
    let preview = preview_community_profile_contents(json_path, content)?;
    let manifest = preview.manifest;
    let profile = preview.profile;

    // An imported profile is new: every problem env entry is rejected.
    gate_custom_env(&profile.launch.custom_env_vars, &Default::default()).map_err(|issue| {
        CommunityExchangeError::InvalidManifest {
            message: issue.to_string(),
        }
    })?;

    let store = ProfileStore::with_base_path(profiles_dir.to_path_buf());
    let profile_name = save_under_free_name(&store, &preview.profile_name, &profile)?;

    Ok(CommunityImportResult {
        profile_path: profiles_dir.join(format!("{profile_name}.toml")),
        profile_name,
        source_path: json_path.to_path_buf(),
        profile,
        manifest,
    })
}

/// Saves `profile` as a new profile under the first free name for `base` and returns that name.
///
/// The publish never replaces a file: when another process takes the chosen name between the
/// check and the write, the next free name is tried, up to `MAX_UNIQUE_NAME_SUFFIX` attempts.
fn save_under_free_name(
    store: &ProfileStore,
    base: &str,
    profile: &GameProfile,
) -> Result<String, CommunityExchangeError> {
    for _ in 0..MAX_UNIQUE_NAME_SUFFIX {
        let name = unique_profile_name(store, base)?;
        match store.save_new(&name, profile) {
            Ok(()) => return Ok(name),
            Err(ProfileStoreError::AlreadyExists(_)) => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(CommunityExchangeError::NoFreeName {
        base: base.to_string(),
        max_suffix: MAX_UNIQUE_NAME_SUFFIX,
    })
}

/// Returns `base` when nothing occupies its file (a dangling symlink counts as taken), else the
/// first free `<base>-N`; `NoFreeName` when every candidate is taken.
fn unique_profile_name(store: &ProfileStore, base: &str) -> Result<String, CommunityExchangeError> {
    store
        .first_free_name(base, MAX_UNIQUE_NAME_SUFFIX)?
        .ok_or_else(|| CommunityExchangeError::NoFreeName {
            base: base.to_string(),
            max_suffix: MAX_UNIQUE_NAME_SUFFIX,
        })
}

pub fn preview_community_profile_import(
    json_path: &Path,
) -> Result<CommunityImportPreview, CommunityExchangeError> {
    let content = read_manifest(json_path)?;
    preview_community_profile_contents(json_path, &content)
}

fn read_manifest(json_path: &Path) -> Result<String, CommunityExchangeError> {
    fs::read_to_string(json_path).map_err(|error| CommunityExchangeError::Io {
        action: "read the community profile JSON".to_string(),
        path: json_path.to_path_buf(),
        message: error.to_string(),
    })
}

/// Previews an already-read community manifest; `json_path` names its source.
///
/// The previewed profile carries the manifest's `metadata.trainer_sha256` as its
/// `community_trainer_sha256`, so every import path (one-click, wizard, catalog) keeps it.
///
/// # Errors
/// Invalid JSON or manifest, or an unsupported schema version.
pub fn preview_community_profile_contents(
    json_path: &Path,
    content: &str,
) -> Result<CommunityImportPreview, CommunityExchangeError> {
    let value: Value =
        serde_json::from_str(content).map_err(|error| CommunityExchangeError::Json {
            path: json_path.to_path_buf(),
            message: error.to_string(),
        })?;

    validate_manifest_value(&value)?;
    let manifest: CommunityProfileManifest =
        serde_json::from_value(value).map_err(|error| CommunityExchangeError::Json {
            path: json_path.to_path_buf(),
            message: error.to_string(),
        })?;

    validate_schema_version(manifest.schema_version)?;

    let profile_name = derive_import_name(&manifest, json_path);
    let required_prefix_deps = manifest.profile.trainer.required_protontricks.clone();
    let mut hydrated_profile = hydrate_imported_profile(&manifest.profile);
    manifest.apply_trainer_hash(&mut hydrated_profile);

    Ok(CommunityImportPreview {
        profile_name,
        source_path: json_path.to_path_buf(),
        profile: hydrated_profile,
        manifest,
        required_prefix_deps,
    })
}
