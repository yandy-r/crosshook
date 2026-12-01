use super::super::community_schema::CommunityProfileManifest;
use super::super::ProfileStore;
use super::error::CommunityExchangeError;
use super::types::CommunityExportResult;
use super::utils::{
    build_metadata, manifest_json, sanitize_profile_for_community_export, write_manifest,
};
use std::path::Path;

/// The community manifest JSON for `profile_name`, exactly the text
/// [`export_community_profile`] writes, without writing anything. Callers
/// that write to a user-chosen path check the target and write it
/// themselves (atomically).
///
/// # Errors
/// Missing or unreadable profile, or serialization failure.
pub fn community_profile_json(
    profiles_dir: &Path,
    profile_name: &str,
) -> Result<String, CommunityExchangeError> {
    let store = ProfileStore::with_base_path(profiles_dir.to_path_buf());
    let profile = store.load(profile_name)?;
    let metadata = build_metadata(&profile);
    let manifest =
        CommunityProfileManifest::new(metadata, sanitize_profile_for_community_export(&profile));
    manifest_json(Path::new(""), &manifest)
}

pub fn export_community_profile(
    profiles_dir: &Path,
    profile_name: &str,
    output_path: &Path,
) -> Result<CommunityExportResult, CommunityExchangeError> {
    let store = ProfileStore::with_base_path(profiles_dir.to_path_buf());
    let profile = store.load(profile_name)?;
    // Metadata (e.g. trainer display name) is derived from the on-disk profile before stripping paths.
    let metadata = build_metadata(&profile);
    let shareable_profile = sanitize_profile_for_community_export(&profile);
    let manifest = CommunityProfileManifest::new(metadata, shareable_profile);

    write_manifest(output_path, &manifest)?;

    Ok(CommunityExportResult {
        profile_name: profile_name.to_string(),
        output_path: output_path.to_path_buf(),
        manifest,
    })
}

#[cfg(test)]
mod json_tests {
    use super::*;
    use crate::profile::GameProfile;

    #[test]
    fn community_profile_json_is_the_text_the_export_writes() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileStore::with_base_path(dir.path().join("profiles"));
        let mut profile = GameProfile::default();
        profile.game.name = "Json Game".into();
        profile.game.executable_path = "/home/deck/Games/game.exe".into();
        store.save("json-game", &profile).unwrap();
        let output = dir.path().join("out.json");

        export_community_profile(&store.base_path, "json-game", &output).unwrap();

        assert_eq!(
            community_profile_json(&store.base_path, "json-game").unwrap(),
            std::fs::read_to_string(&output).unwrap()
        );
    }
}
