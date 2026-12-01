mod executable;
mod hardening;
mod manifest;
mod scan;

use std::fs;
use std::path::{Path, PathBuf};

use crate::steam::models::SteamLibrary;

/// A temporary Steam library with `steamapps/{common,compatdata}`.
pub(super) struct Library {
    pub(super) dir: tempfile::TempDir,
}

impl Library {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().expect("library dir");
        fs::create_dir_all(dir.path().join("steamapps/common")).expect("common");
        Self { dir }
    }

    pub(super) fn root(&self) -> &Path {
        self.dir.path()
    }

    pub(super) fn steamapps(&self) -> PathBuf {
        self.root().join("steamapps")
    }

    pub(super) fn common(&self) -> PathBuf {
        self.steamapps().join("common")
    }

    pub(super) fn as_steam_library(&self) -> SteamLibrary {
        SteamLibrary {
            path: self.root().to_path_buf(),
            steamapps_path: self.steamapps(),
        }
    }

    /// Writes `appmanifest_<id>.acf` with the given fields.
    pub(super) fn write_manifest(
        &self,
        file_id: &str,
        app_id: &str,
        name: &str,
        install_dir: &str,
        state_flags: u32,
    ) {
        fs::write(
            self.steamapps().join(format!("appmanifest_{file_id}.acf")),
            format!(
                "\"AppState\"\n{{\n  \"appid\" \"{app_id}\"\n  \"name\" \"{name}\"\n  \"installdir\" \"{install_dir}\"\n  \"StateFlags\" \"{state_flags}\"\n}}\n"
            ),
        )
        .expect("manifest");
    }

    /// Creates `common/<dir>/<file>` for each relative file path.
    pub(super) fn write_game_files(&self, dir: &str, files: &[&str]) {
        for file in files {
            let path = self.common().join(dir).join(file);
            fs::create_dir_all(path.parent().expect("parent")).expect("game dirs");
            fs::write(path, b"x").expect("game file");
        }
    }

    /// Installs a game: manifest (fully installed) plus its files.
    pub(super) fn install_game(&self, app_id: &str, name: &str, dir: &str, files: &[&str]) {
        self.write_manifest(app_id, app_id, name, dir, 4);
        self.write_game_files(dir, files);
    }
}

/// Creates a fake Proton install (`<dir>/proton`).
pub(super) fn create_tool(dir: &Path) {
    fs::create_dir_all(dir).expect("tool dir");
    fs::write(dir.join("proton"), b"#!/bin/sh\n").expect("proton file");
}

/// Writes `<steam_root>/config/config.vdf`.
pub(super) fn write_steam_config(steam_root: &Path, content: &str) {
    let config_dir = steam_root.join("config");
    fs::create_dir_all(&config_dir).expect("config dir");
    fs::write(config_dir.join("config.vdf"), content).expect("config.vdf");
}
