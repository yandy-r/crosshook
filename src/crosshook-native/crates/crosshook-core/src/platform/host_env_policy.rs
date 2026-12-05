//! Environment allow-list for native host commands of supervised jobs
//! (YAN-1757).
//!
//! Under Flatpak, every supervised job's host command (install, update,
//! run-executable, winetricks/protontricks) runs through
//! `flatpak-spawn --host --watch-bus --clear-env`, so the host child gets only
//! the variables the job builder passes. Natively,
//! [`super::gateway::host_command_with_isolated_env_lifecycle_inner`] gives the
//! child the same: it clears the environment and sets the builder's variables
//! plus the desktop-session variables below, read from CrossHook's own
//! environment.
//!
//! The builder variables are the Flatpak set: `host_environment_map` (`HOME`,
//! `USER`, `LOGNAME`, `SHELL`, `PATH`, `DISPLAY`, `WAYLAND_DISPLAY`,
//! `XDG_RUNTIME_DIR`, `DBUS_SESSION_BUS_ADDRESS`) and the job's Wine/Proton
//! variables (`WINEPREFIX`, `STEAM_COMPAT_DATA_PATH`,
//! `STEAM_COMPAT_CLIENT_INSTALL_PATH`, `WINE`, `WINELOADER`, `WINESERVER`,
//! `WINEDLLOVERRIDES`, the check scope). Builder values win over passed-through
//! ones.
//!
//! The session variables are what a native desktop child needs that the
//! builders do not set, because under Flatpak the sandbox values are not the
//! host's:
//!
//! - `XAUTHORITY`: X11 auth cookie when it is not at `~/.Xauthority` (GDM,
//!   SDDM). Under Flatpak the builder passes the host value it looked up.
//! - `LANG`, `LANGUAGE`, `LC_*`: locale, so installers and Wine show the
//!   user's language.
//! - `TZ`: time zone.
//! - `XDG_*`: base and session directories (`XDG_DATA_HOME`,
//!   `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_DATA_DIRS`,
//!   `XDG_SESSION_TYPE`, `XDG_CURRENT_DESKTOP`, …), used by winetricks'
//!   cache and Wine's desktop integration.
//! - `TMPDIR`: the user's temporary directory.
//! - `http_proxy`, `https_proxy`, `ftp_proxy`, `all_proxy`, `no_proxy` (both
//!   cases), `SSL_CERT_FILE`, `SSL_CERT_DIR`: network setup for winetricks
//!   downloads.
//!
//! Everything else (loader variables such as `LD_PRELOAD`, GPU selectors,
//! toolkit, logging and Wine/Proton debug settings, credential sockets) is
//! dropped, as it is under Flatpak. Profile settings still reach games
//! through the launch paths, which this does not touch.

use std::collections::BTreeMap;
use std::ffi::OsString;

/// Parent variables passed through by exact name.
const NATIVE_SESSION_PASSTHROUGH_KEYS: &[&str] = &[
    "LANG",
    "LANGUAGE",
    "TZ",
    "XAUTHORITY",
    "TMPDIR",
    "http_proxy",
    "https_proxy",
    "ftp_proxy",
    "all_proxy",
    "no_proxy",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "FTP_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
];

/// Parent variables passed through by prefix (the name must be longer than
/// the prefix).
const NATIVE_SESSION_PASSTHROUGH_PREFIXES: &[&str] = &["LC_", "XDG_"];

/// Whether the parent variable `key` is passed to a native isolated child.
pub(crate) fn is_native_session_passthrough_key(key: &str) -> bool {
    NATIVE_SESSION_PASSTHROUGH_KEYS.contains(&key)
        || NATIVE_SESSION_PASSTHROUGH_PREFIXES
            .iter()
            .any(|prefix| key.len() > prefix.len() && key.starts_with(prefix))
}

/// The allow-listed subset of `parent` (non-UTF-8 names are dropped).
pub(crate) fn native_session_passthrough(
    parent: impl IntoIterator<Item = (OsString, OsString)>,
) -> BTreeMap<OsString, OsString> {
    parent
        .into_iter()
        .filter(|(key, _)| key.to_str().is_some_and(is_native_session_passthrough_key))
        .collect()
}
