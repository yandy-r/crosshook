//! Harness: tempdir stores, one shared writer, a subscribed event bus and a
//! minimal real Steam root fixture.

use std::fs;
use std::path::PathBuf;

use crosshook_core::metadata::MetadataStore;
use crosshook_core::profile::{GameProfile, ProfileStore};
use crosshook_core::settings::SettingsStore;
use tempfile::TempDir;

use crate::services::profiles::ProfileWriter;
use crate::services::steam_library::SteamLibraryService;
use crate::{AppEvent, EventBus, EventReceiver};

/// Steam library service over tempdir stores plus a receiver subscribed
/// before any write.
pub(super) struct Harness {
    /// Keeps the tempdir alive for the harness lifetime.
    pub(super) root: TempDir,
    pub(super) profiles: ProfileStore,
    pub(super) settings: SettingsStore,
    pub(super) metadata: MetadataStore,
    pub(super) writer: ProfileWriter,
    pub(super) service: SteamLibraryService,
    pub(super) events: EventReceiver,
}

impl Harness {
    pub(super) fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let profiles = ProfileStore::with_base_path(root.path().join("profiles"));
        let settings = SettingsStore::with_base_path(root.path().join("config"));
        let bus = EventBus::default();
        let events = bus.subscribe();
        let metadata = MetadataStore::open_in_memory().unwrap();
        let writer = ProfileWriter::new(profiles.clone(), metadata.clone(), settings.clone(), bus);
        let service = SteamLibraryService::new(profiles.clone(), writer.clone());
        Self {
            root,
            profiles,
            settings,
            metadata,
            writer,
            service,
            events,
        }
    }

    /// Next already-published event, or `None` when nothing is queued.
    pub(super) async fn next_event(&mut self) -> Option<AppEvent> {
        tokio::time::timeout(std::time::Duration::from_millis(50), self.events.recv())
            .await
            .ok()
            .flatten()
    }

    /// The fake Steam root (`<root>/steam`); its `steamapps` exists so
    /// discovery accepts it as the configured client path.
    pub(super) fn steam_root(&self) -> PathBuf {
        let steam = self.root.path().join("steam");
        fs::create_dir_all(steam.join("steamapps/common")).unwrap();
        steam
    }

    /// The configured client path as the IPC layer receives it.
    pub(super) fn steam_path(&self) -> Option<String> {
        Some(self.steam_root().display().to_string())
    }

    /// Installs a fully installed Windows game: manifest plus `<dir>/<dir>.exe`.
    pub(super) fn install_game(&self, app_id: &str, name: &str, dir: &str) {
        let steamapps = self.steam_root().join("steamapps");
        fs::write(
            steamapps.join(format!("appmanifest_{app_id}.acf")),
            format!(
                "\"AppState\"\n{{\n  \"appid\" \"{app_id}\"\n  \"name\" \"{name}\"\n  \"installdir\" \"{dir}\"\n  \"StateFlags\" \"4\"\n}}\n"
            ),
        )
        .unwrap();
        let game_dir = steamapps.join("common").join(dir);
        fs::create_dir_all(&game_dir).unwrap();
        fs::write(game_dir.join(format!("{dir}.exe")), b"x").unwrap();
    }

    /// Saves a profile that already owns `app_id`.
    pub(super) fn save_profile_for(&self, name: &str, app_id: &str) {
        let mut profile = GameProfile::default();
        profile.steam.app_id = app_id.to_string();
        self.profiles.save(name, &profile).unwrap();
    }
}
