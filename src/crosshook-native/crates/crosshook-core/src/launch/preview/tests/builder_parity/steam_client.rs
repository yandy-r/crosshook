//! The parity fixtures pin the Steam client (YAN-3083).

use std::path::Path;

use super::{cases, request_for, Runner};
use crate::steam::resolve_steam_client_install_path;

/// The builder and the preview each resolve the Steam client, and a fixture
/// client that does not validate falls back to `$HOME`, which other tests in
/// this binary change while these run (YAN-3083). Every case must therefore
/// pin a client root that resolves to itself.
#[test]
fn parity_cases_pin_a_steam_client_that_resolves_without_home() {
    for case in cases() {
        let work_dir = tempfile::tempdir().expect("work dir");
        let (_fixture_dir, request) = request_for(case, work_dir.path());
        let pinned = request.steam.steam_client_install_path.as_str();
        let compatdata = match case.runner {
            Runner::Steam => request.steam.compatdata_path.as_str(),
            _ => request.runtime.prefix_path.as_str(),
        };

        assert_eq!(
            resolve_steam_client_install_path(compatdata, pinned),
            Path::new(pinned),
            "{case:?}"
        );
    }
}
