use std::collections::BTreeMap;
use std::env;

use crate::launch::LaunchRequest;
use crate::platform::{self, normalize_flatpak_host_path, HostX11Display};
use crate::steam::resolve_steam_client_install_path;

use super::{path_resolution::resolve_proton_paths, DEFAULT_HOST_PATH, DEFAULT_SHELL};

pub(crate) fn env_value(key: &str, default: &str) -> String {
    env::var(key).unwrap_or_else(|_| default.to_string())
}

/// Inserts the Steam compat-data, Steam client install and `WINEPREFIX` paths for `request`.
pub(crate) fn merge_steam_compat_env(map: &mut BTreeMap<String, String>, request: &LaunchRequest) {
    let normalized_compatdata_path = normalize_flatpak_host_path(&request.steam.compatdata_path);
    let normalized_steam_client_install_path =
        normalize_flatpak_host_path(&request.steam.steam_client_install_path);
    map.insert(
        "STEAM_COMPAT_DATA_PATH".to_string(),
        normalized_compatdata_path.trim().to_string(),
    );
    map.insert(
        "STEAM_COMPAT_CLIENT_INSTALL_PATH".to_string(),
        normalized_steam_client_install_path.trim().to_string(),
    );
    map.insert(
        "WINEPREFIX".to_string(),
        std::path::Path::new(normalized_compatdata_path.trim())
            .join("pfx")
            .to_string_lossy()
            .into_owned(),
    );
}

pub(crate) fn resolve_flatpak_host_dbus_session_bus_address_with<F>(
    session_bus_address: &str,
    xdg_runtime_dir: &str,
    host_path_exists: F,
) -> String
where
    F: Fn(&str) -> bool,
{
    let trimmed_address = session_bus_address.trim();
    if trimmed_address.is_empty() {
        return String::new();
    }
    if let Some(path) = trimmed_address.strip_prefix("unix:path=") {
        let delimiter_index = path.find([',', ';']);
        let path_component = delimiter_index.map_or(path, |idx| &path[..idx]);
        let suffix = delimiter_index.map_or("", |idx| &path[idx..]);
        if host_path_exists(path_component) {
            return trimmed_address.to_string();
        }
        let trimmed_runtime_dir = xdg_runtime_dir.trim().trim_end_matches('/');
        if trimmed_runtime_dir.is_empty() {
            return String::new();
        }
        let candidate = format!("{trimmed_runtime_dir}/bus");
        if host_path_exists(candidate.as_str()) {
            return format!("unix:path={candidate}{suffix}");
        }
        return String::new();
    }
    trimmed_address.to_string()
}

pub(crate) fn resolve_host_dbus_session_bus_address() -> String {
    let session_bus_address = env_value("DBUS_SESSION_BUS_ADDRESS", "");
    if !platform::is_flatpak() {
        return session_bus_address;
    }
    let xdg_runtime_dir = env_value("XDG_RUNTIME_DIR", "");
    resolve_flatpak_host_dbus_session_bus_address_with(
        session_bus_address.as_str(),
        xdg_runtime_dir.as_str(),
        platform::normalized_path_exists_on_host,
    )
}

/// The X11 display a host child should get, or `None` to omit `DISPLAY`.
///
/// Outside Flatpak the process's own `DISPLAY` is the host value (its
/// `XAUTHORITY` is inherited, so none is added). Inside Flatpak the sandbox
/// values are never the host's (no `DISPLAY` on a Wayland session under
/// `fallback-x11`; `:99` and a sandbox-only `XAUTHORITY` on an X11 session),
/// so the host session's values from `host_lookup` are used, and nothing is
/// passed when they cannot be resolved. An empty `DISPLAY` is never returned.
pub(crate) fn resolve_host_x11_display_with<F>(
    flatpak: bool,
    process_display: Option<&str>,
    host_lookup: F,
) -> Option<HostX11Display>
where
    F: FnOnce() -> Option<HostX11Display>,
{
    let resolved = if flatpak {
        host_lookup()
    } else {
        process_display.map(|display| HostX11Display {
            display: display.to_string(),
            xauthority: None,
        })
    }?;
    let display = resolved.display.trim().to_string();
    (!display.is_empty()).then(|| HostX11Display {
        display,
        xauthority: resolved
            .xauthority
            .map(|path| path.trim().to_string())
            .filter(|path| !path.is_empty()),
    })
}

/// [`resolve_host_x11_display_with`] for the running process.
pub(crate) fn resolve_host_x11_display() -> Option<HostX11Display> {
    let process_display = env::var("DISPLAY").ok();
    resolve_host_x11_display_with(
        platform::is_flatpak(),
        process_display.as_deref(),
        platform::flatpak_host_x11_display,
    )
}

/// Host-style environment keys shared by Proton helpers and trainer/game launches.
///
/// `DISPLAY` (and, under Flatpak, the host `XAUTHORITY`) is present only when
/// a host display is known ([`resolve_host_x11_display`]); an empty `DISPLAY`
/// is never passed.
pub fn host_environment_map() -> BTreeMap<String, String> {
    host_environment_map_with(resolve_host_x11_display())
}

/// User-set Mesa adapter selectors for Flatpak game and trainer launches.
/// Read through the renderer restore so only the user's value crosses to the host.
pub(crate) fn flatpak_launch_gpu_selectors() -> impl Iterator<Item = (&'static str, String)> {
    ["MESA_VK_DEVICE_SELECT", "DRI_PRIME"]
        .into_iter()
        .filter_map(|key| {
            let value = platform::inherited_env::user_var_os(key)?
                .into_string()
                .ok()?;
            Some((key, value))
        })
}

pub(crate) fn launch_environment_map(
    flatpak: bool,
    custom_env: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut env = host_environment_map();
    if flatpak {
        // Custom values use the gateway's private file handoff instead of argv.
        env.extend(
            flatpak_launch_gpu_selectors()
                .filter(|(key, _)| !custom_env.contains_key(*key))
                .map(|(key, value)| (key.to_owned(), value)),
        );
    }
    env
}

pub(crate) fn host_environment_map_with(
    host_display: Option<HostX11Display>,
) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    m.insert("HOME".to_string(), env_value("HOME", ""));
    m.insert("USER".to_string(), env_value("USER", ""));
    m.insert("LOGNAME".to_string(), env_value("LOGNAME", ""));
    m.insert("SHELL".to_string(), env_value("SHELL", DEFAULT_SHELL));
    m.insert("PATH".to_string(), env_value("PATH", DEFAULT_HOST_PATH));
    if let Some(host_display) = host_display {
        m.insert("DISPLAY".to_string(), host_display.display);
        if let Some(xauthority) = host_display.xauthority {
            m.insert("XAUTHORITY".to_string(), xauthority);
        }
    }
    m.insert(
        "WAYLAND_DISPLAY".to_string(),
        env_value("WAYLAND_DISPLAY", ""),
    );
    m.insert(
        "XDG_RUNTIME_DIR".to_string(),
        env_value("XDG_RUNTIME_DIR", ""),
    );
    m.insert(
        "DBUS_SESSION_BUS_ADDRESS".to_string(),
        resolve_host_dbus_session_bus_address(),
    );
    m
}

pub fn merge_runtime_proton_into_map(
    map: &mut BTreeMap<String, String>,
    prefix_path: &str,
    steam_client_install_path: &str,
) {
    let normalized_prefix_path = normalize_flatpak_host_path(prefix_path);
    let resolved_paths = resolve_proton_paths(std::path::Path::new(normalized_prefix_path.trim()));
    map.insert(
        "WINEPREFIX".to_string(),
        resolved_paths
            .wine_prefix_path
            .to_string_lossy()
            .into_owned(),
    );
    map.insert(
        "STEAM_COMPAT_DATA_PATH".to_string(),
        resolved_paths
            .compat_data_path
            .to_string_lossy()
            .into_owned(),
    );
    let steam_client_install_path =
        resolve_steam_client_install_path(prefix_path, steam_client_install_path);
    if !steam_client_install_path.as_os_str().is_empty() {
        map.insert(
            "STEAM_COMPAT_CLIENT_INSTALL_PATH".to_string(),
            steam_client_install_path.to_string_lossy().into_owned(),
        );
    }
}

pub fn merge_optimization_and_custom_into_map(
    map: &mut BTreeMap<String, String>,
    optimization_env: &[(String, String)],
    custom_env_vars: &BTreeMap<String, String>,
) {
    for (key, value) in optimization_env {
        map.insert(key.clone(), value.clone());
    }
    for (key, value) in custom_env_vars {
        map.insert(key.clone(), value.clone());
    }
}
