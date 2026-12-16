//! Machine-local prefix dependencies (`[local_override.trainer] extra_protontricks`) stay
//! local through load, save and community export (YAN-1523).

use std::fs;

use tempfile::tempdir;

use crate::profile::exchange::community_profile_json;
use crate::profile::toml_store::ProfileStore;
use crate::profile::GameProfile;

const HAND_EDITED: &str = r#"
[game]
name = "Test Game"

[trainer]
required_protontricks = ["vcrun2019"]

[local_override.trainer]
extra_protontricks = ["xact", "vcrun2019", "xact"]
"#;

fn store_with_hand_edited_profile() -> (tempfile::TempDir, ProfileStore) {
    let temp_dir = tempdir().unwrap();
    let base = temp_dir.path().join("profiles");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("game.toml"), HAND_EDITED).unwrap();
    (temp_dir, ProfileStore::with_base_path(base))
}

fn stored(store: &ProfileStore) -> GameProfile {
    toml::from_str(&fs::read_to_string(store.base_path.join("game.toml")).unwrap()).unwrap()
}

#[test]
fn load_keeps_local_verbs_local_and_prefix_dependencies_merges_them_once() {
    let (_dir, store) = store_with_hand_edited_profile();
    let loaded = store.load("game").unwrap();

    assert_eq!(loaded.trainer.required_protontricks, ["vcrun2019"]);
    assert_eq!(
        loaded.local_override.trainer.extra_protontricks,
        ["xact", "vcrun2019"]
    );
    assert_eq!(loaded.prefix_dependencies(), ["vcrun2019", "xact"]);
    // Later consumers re-run the merge on the loaded profile; it must not change the lists.
    let effective = loaded.effective_profile();
    assert_eq!(effective.trainer.required_protontricks, ["vcrun2019"]);
    assert_eq!(effective.prefix_dependencies(), ["vcrun2019", "xact"]);
}

#[test]
fn save_after_load_keeps_local_verbs_out_of_the_portable_list() {
    let (_dir, store) = store_with_hand_edited_profile();
    let loaded = store.load("game").unwrap();
    store.save("game", &loaded).unwrap();

    let on_disk = stored(&store);
    assert_eq!(on_disk.trainer.required_protontricks, ["vcrun2019"]);
    assert_eq!(
        on_disk.local_override.trainer.extra_protontricks,
        ["xact", "vcrun2019"]
    );
    assert_eq!(store.load("game").unwrap(), loaded);
}

#[test]
fn portable_edits_after_load_persist_without_touching_local_verbs() {
    let (_dir, store) = store_with_hand_edited_profile();
    let mut loaded = store.load("game").unwrap();
    // The editor only changes the portable list: drop one verb, add another.
    loaded.trainer.required_protontricks = vec!["dotnet48".to_owned()];
    store.save("game", &loaded).unwrap();

    let on_disk = stored(&store);
    assert_eq!(on_disk.trainer.required_protontricks, ["dotnet48"]);
    // `vcrun2019` left the portable list but is still declared locally.
    assert_eq!(
        on_disk.local_override.trainer.extra_protontricks,
        ["xact", "vcrun2019"]
    );
    assert_eq!(
        store.load("game").unwrap().prefix_dependencies(),
        ["dotnet48", "xact", "vcrun2019"]
    );
}

#[test]
fn local_verb_made_portable_stays_declared_locally() {
    let (_dir, store) = store_with_hand_edited_profile();
    let mut loaded = store.load("game").unwrap();
    loaded.trainer.required_protontricks.push("xact".to_owned());
    store.save("game", &loaded).unwrap();

    let on_disk = stored(&store);
    assert_eq!(on_disk.trainer.required_protontricks, ["vcrun2019", "xact"]);
    assert_eq!(
        on_disk.local_override.trainer.extra_protontricks,
        ["xact", "vcrun2019"]
    );
    assert_eq!(on_disk.prefix_dependencies(), ["vcrun2019", "xact"]);
}

#[test]
fn community_export_omits_local_verbs() {
    let (_dir, store) = store_with_hand_edited_profile();
    let json = community_profile_json(&store.base_path, "game").unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&json).unwrap();
    let trainer = &manifest["profile"]["trainer"];

    assert_eq!(
        trainer["required_protontricks"],
        serde_json::json!(["vcrun2019"])
    );
    assert!(
        !json.contains("xact"),
        "local verb leaked into export: {json}"
    );
}
