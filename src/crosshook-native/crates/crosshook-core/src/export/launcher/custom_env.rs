//! Which profile custom env vars an exported trainer launcher writes.
//!
//! Exports follow the launch rule (YAN-2822, YAN-3534): a runtime-reserved
//! key ([`is_reserved_env_key`]) is left out of the script, never refused.
//! The one exception is a custom `WINEPREFIX`, spelled exactly so: the
//! launcher is a standalone script run outside CrossHook, and it keeps
//! honouring a custom prefix as before (the umu branch then sets no
//! `WINEPREFIX` of its own).

use std::collections::BTreeMap;

use crate::protondb::is_reserved_env_key;

use super::types::SteamExternalLauncherExportRequest;

/// The reserved key an exported launcher still writes.
pub(super) const KEPT_RESERVED_KEY: &str = "WINEPREFIX";

/// `true` when the exported launcher leaves `key` out.
pub(super) fn is_dropped_from_export(key: &str) -> bool {
    key != KEPT_RESERVED_KEY && is_reserved_env_key(key)
}

/// The request with the keys an exported launcher leaves out removed, and
/// those keys in order.
pub(super) fn without_dropped_custom_env(
    request: &SteamExternalLauncherExportRequest,
) -> (SteamExternalLauncherExportRequest, Vec<String>) {
    let mut kept = request.clone();
    let (dropped, custom_env_vars): (BTreeMap<_, _>, BTreeMap<_, _>) =
        std::mem::take(&mut kept.custom_env_vars)
            .into_iter()
            .partition(|(key, _)| is_dropped_from_export(key));
    kept.custom_env_vars = custom_env_vars;
    (kept, dropped.into_keys().collect())
}
