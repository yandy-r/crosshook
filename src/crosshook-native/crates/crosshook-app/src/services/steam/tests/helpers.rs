use std::path::Path;

use crosshook_core::metadata::MetadataStore;
use crosshook_core::settings::SettingsStore;

use super::super::SteamService;

pub(super) fn service(root: &Path, metadata: MetadataStore) -> SteamService {
    SteamService::new(
        metadata,
        SettingsStore::with_base_path(root.join("settings")),
    )
}

pub(super) fn create_proton(root: &Path, name: &str) {
    let tool = root.join("compatibilitytools.d").join(name);
    std::fs::create_dir_all(root.join("steamapps")).unwrap();
    std::fs::create_dir_all(&tool).unwrap();
    std::fs::write(tool.join("proton"), b"#!/bin/sh\n").unwrap();
}

pub(super) const PNG: &[u8] =
    b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\x00\x00\x00\x01";
