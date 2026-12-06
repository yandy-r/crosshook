//! Pure dependency-tool selection shared by check and install.

use std::path::Path;

use crosshook_core::launch::{METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH};
use crosshook_core::prefix_deps::validation::parse_nonzero_steam_app_id;
use crosshook_core::prefix_deps::{BinaryDetectionResult, PrefixDepsTool};
use crosshook_core::profile::{resolve_launch_method, GameProfile};

use super::types::ToolFallback;

/// The tool a check or install runs with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTool {
    /// Tool binary: an absolute path or a bare name resolved on PATH.
    pub binary_path: String,
    /// Tool kind (decides the argv shape).
    pub tool: PrefixDepsTool,
    /// Canonical Steam App ID; always `None` for winetricks.
    pub steam_app_id: Option<String>,
    /// The profile's Proton build winetricks runs with; always `None` for
    /// protontricks (it resolves the app's Proton itself).
    pub proton_path: Option<String>,
    /// Why winetricks runs although detection named protontricks; never
    /// silent: the panels report it.
    pub fallback: Option<ToolFallback>,
}

/// What the selection knows about the profile and the target prefix.
#[derive(Debug, Clone, Copy, Default)]
pub struct ToolContext<'a> {
    /// Raw Steam App ID of the profile (parsed again).
    pub steam_app_id: Option<&'a str>,
    /// The profile's Proton build ([`profile_proton_path`]).
    pub proton_path: Option<&'a str>,
    /// Prefix the check or install targets, as requested.
    pub prefix_path: &'a str,
    /// The same prefix canonicalized (symlinks resolved), when it resolves.
    pub canonical_prefix_path: Option<&'a str>,
    /// The profile launches through Steam, so Steam's Proton for its App ID
    /// is the profile's Proton.
    pub steam_launch: bool,
}

/// Why no tool could be selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolSelectionError {
    /// Neither winetricks nor protontricks was found.
    NotFound,
    /// Only protontricks is available and the profile has no valid Steam App ID.
    ProtontricksNeedsAppId,
    /// Only protontricks is available, but the prefix is not Steam's
    /// `compatdata/<App ID>` prefix, which protontricks always targets.
    ProtontricksPrefixMismatch,
    /// winetricks would run, but the profile has no Proton build to run it
    /// with (never the host's system Wine).
    ProtonRequired,
}

/// Selects the tool for `detection` and the profile in `context`.
///
/// protontricks always works on Steam's `compatdata/<App ID>/pfx` with the
/// Proton Steam picked for that App ID, so it runs only when the target
/// prefix (as requested or canonicalized) is that prefix for the profile's
/// valid nonzero App ID. For a Steam-launched profile it is then preferred
/// over winetricks found on PATH (`protontricks_on_path`); a settings
/// override of winetricks is honoured, and a Proton-run profile keeps
/// winetricks with its own Proton build.
/// winetricks needs the profile's Proton build: it is never left to the
/// host's system Wine on a Proton prefix. When protontricks cannot run,
/// winetricks on PATH (`winetricks_on_path`) is the fallback. Each lookup
/// runs only when its branch needs it. When protontricks was named and
/// winetricks runs in its place, [`ResolvedTool::fallback`] says why.
///
/// # Errors
/// [`ToolSelectionError::NotFound`] when detection found nothing;
/// [`ToolSelectionError::ProtontricksNeedsAppId`] /
/// [`ToolSelectionError::ProtontricksPrefixMismatch`] when protontricks
/// cannot run and winetricks is not on PATH;
/// [`ToolSelectionError::ProtonRequired`] when winetricks is selected and the
/// profile has no Proton path.
pub fn resolve_tool(
    detection: &BinaryDetectionResult,
    context: &ToolContext<'_>,
    winetricks_on_path: impl FnOnce() -> Option<String>,
    protontricks_on_path: impl FnOnce() -> Option<String>,
) -> Result<ResolvedTool, ToolSelectionError> {
    let binary_path = match (&detection.binary_path, detection.found) {
        (Some(path), true) if !path.is_empty() => path.clone(),
        _ => return Err(ToolSelectionError::NotFound),
    };
    let tool = detection.tool_type.unwrap_or_else(|| {
        if detection.binary_name.contains("protontricks") {
            PrefixDepsTool::Protontricks
        } else {
            PrefixDepsTool::Winetricks
        }
    });
    let app_id = context.steam_app_id.and_then(parse_nonzero_steam_app_id);
    let steam_prefix_app_id = app_id.as_deref().filter(|app_id| {
        std::iter::once(context.prefix_path)
            .chain(context.canonical_prefix_path)
            .any(|prefix| is_steam_compatdata_prefix(prefix, app_id))
    });
    match tool {
        PrefixDepsTool::Protontricks => {
            if let Some(app_id) = steam_prefix_app_id {
                return Ok(protontricks(binary_path, app_id));
            }
            let (error, fallback) = if app_id.is_some() {
                (
                    ToolSelectionError::ProtontricksPrefixMismatch,
                    ToolFallback::ProtontricksPrefixMismatch,
                )
            } else {
                (
                    ToolSelectionError::ProtontricksNeedsAppId,
                    ToolFallback::ProtontricksNeedsAppId,
                )
            };
            let winetricks = winetricks_on_path().ok_or(error)?;
            winetricks_with_proton(winetricks, context.proton_path).map(|resolved| ResolvedTool {
                fallback: Some(fallback),
                ..resolved
            })
        }
        PrefixDepsTool::Winetricks => {
            let prefer_protontricks = context.steam_launch && !is_settings_override(detection);
            if let Some(app_id) = steam_prefix_app_id.filter(|_| prefer_protontricks) {
                if let Some(protontricks_path) = protontricks_on_path() {
                    return Ok(protontricks(protontricks_path, app_id));
                }
            }
            winetricks_with_proton(binary_path, context.proton_path)
        }
    }
}

fn protontricks(binary_path: String, app_id: &str) -> ResolvedTool {
    ResolvedTool {
        binary_path,
        tool: PrefixDepsTool::Protontricks,
        steam_app_id: Some(app_id.to_string()),
        proton_path: None,
        fallback: None,
    }
}

fn winetricks_with_proton(
    binary_path: String,
    proton_path: Option<&str>,
) -> Result<ResolvedTool, ToolSelectionError> {
    let proton_path = proton_path
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .ok_or(ToolSelectionError::ProtonRequired)?;
    Ok(ResolvedTool {
        binary_path,
        tool: PrefixDepsTool::Winetricks,
        steam_app_id: None,
        proton_path: Some(proton_path.to_string()),
        fallback: None,
    })
}

/// Detection `source` of a binary picked from the Settings override path.
pub(super) const SETTINGS_SOURCE: &str = "settings";

/// Detection picked the binary from the Settings override path.
fn is_settings_override(detection: &BinaryDetectionResult) -> bool {
    detection.source == SETTINGS_SOURCE
}

/// A profile's tool selection with what the panels report about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ToolSelection {
    /// The binary detection used is the Settings override path.
    pub from_settings: bool,
    /// A Settings override path is set but detection could not use it.
    pub settings_path_unusable: bool,
    /// The selected tool, or why none can run.
    pub result: Result<ResolvedTool, ToolSelectionError>,
}

impl ToolSelection {
    /// Why the tool that runs is not the one Settings or detection named:
    /// an unusable Settings path first, as it explains the rest. `None`
    /// when no tool runs.
    pub(super) fn fallback(&self) -> Option<ToolFallback> {
        let resolved = self.result.as_ref().ok()?;
        if self.settings_path_unusable {
            return Some(ToolFallback::SettingsPathUnusable);
        }
        resolved.fallback
    }
}

/// Whether `prefix_path` (a compat-data root or its `pfx`) is Steam's
/// `compatdata/<app_id>` prefix: the only prefix protontricks works on. A
/// lexical check: the trailing components, never the filesystem.
pub fn is_steam_compatdata_prefix(prefix_path: &str, app_id: &str) -> bool {
    let path = Path::new(prefix_path.trim());
    let root = if path.file_name().is_some_and(|name| name == "pfx") {
        path.parent()
    } else {
        Some(path)
    };
    root.is_some_and(|root| {
        root.file_name().is_some_and(|name| name == app_id)
            && root
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|name| name == "compatdata")
    })
}

/// The Proton build of the profile's launch method: `steam.proton_path` for
/// Steam launches, `runtime.proton_path` for Proton runs, none for native
/// games. Empty paths are none.
pub fn profile_proton_path(effective: &GameProfile) -> Option<String> {
    let path = match resolve_launch_method(effective) {
        METHOD_STEAM_APPLAUNCH => &effective.steam.proton_path,
        METHOD_PROTON_RUN => &effective.runtime.proton_path,
        _ => return None,
    };
    let path = path.trim();
    (!path.is_empty()).then(|| path.to_string())
}

/// The profile's Steam App ID: `steam.app_id`, else `runtime.steam_app_id`,
/// each only when it is a valid nonzero `u32`.
pub fn profile_steam_app_id(effective: &GameProfile) -> Option<String> {
    parse_nonzero_steam_app_id(&effective.steam.app_id)
        .or_else(|| parse_nonzero_steam_app_id(&effective.runtime.steam_app_id))
}
