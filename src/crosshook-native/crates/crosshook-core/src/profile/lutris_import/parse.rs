use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::error::LutrisImportError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LutrisGameConfig {
    pub name: Option<String>,
    #[serde(rename = "game-slug")]
    pub game_slug: Option<String>,
    pub runner: Option<String>,
    pub game: Option<LutrisGameSection>,
    pub system: Option<LutrisSystemSection>,
    pub wine: Option<LutrisWineSection>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LutrisGameSection {
    pub exe: Option<String>,
    pub args: Option<String>,
    pub working_dir: Option<String>,
    pub prefix: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LutrisSystemSection {
    pub env: Option<BTreeMap<String, String>>,
    pub gamemode: Option<bool>,
    pub mangohud: Option<bool>,
    pub gamescope: Option<bool>,
    pub gamescope_hdr: Option<bool>,
    pub gamescope_force_grab_cursor: Option<bool>,
    pub gamescope_output_res: Option<String>,
    pub gamescope_game_res: Option<String>,
    pub gamescope_window_mode: Option<String>,
    pub gamescope_fsr_sharpness: Option<String>,
    pub gamescope_fps_limiter: Option<String>,
    pub gamescope_flags: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LutrisWineSection {
    pub version: Option<String>,
    pub vkd3d: Option<bool>,
    pub dxvk_nvapi: Option<bool>,
    pub esync: Option<bool>,
    pub fsync: Option<bool>,
}

const MAX_LUTRIS_CONFIG_BYTES: u64 = 512 * 1024;

/// Parses an already-opened Lutris config. The type and size checks use the
/// handle (`fstat`), so the file read is the file checked; `path` only names
/// the config in errors.
pub(crate) fn parse_lutris_yaml_file(
    file: File,
    path: &Path,
) -> Result<LutrisGameConfig, LutrisImportError> {
    let io_error = |action: &str, message: String| LutrisImportError::Io {
        action: action.to_string(),
        path: path.to_path_buf(),
        message,
    };
    let metadata = file
        .metadata()
        .map_err(|err| io_error("stat", err.to_string()))?;
    if !metadata.is_file() {
        return Err(io_error("read", "not a regular file".to_string()));
    }
    if metadata.len() > MAX_LUTRIS_CONFIG_BYTES {
        return Err(io_error(
            "read",
            format!(
                "file size {} bytes exceeds maximum of {} bytes",
                metadata.len(),
                MAX_LUTRIS_CONFIG_BYTES
            ),
        ));
    }

    let mut contents = String::new();
    file.take(MAX_LUTRIS_CONFIG_BYTES + 1)
        .read_to_string(&mut contents)
        .map_err(|err| io_error("read", err.to_string()))?;
    if contents.len() as u64 > MAX_LUTRIS_CONFIG_BYTES {
        return Err(io_error(
            "read",
            format!("file exceeds maximum of {MAX_LUTRIS_CONFIG_BYTES} bytes"),
        ));
    }

    serde_yaml_ng::from_str(&contents).map_err(|err| LutrisImportError::Yaml {
        path: path.to_path_buf(),
        message: err.to_string(),
    })
}
