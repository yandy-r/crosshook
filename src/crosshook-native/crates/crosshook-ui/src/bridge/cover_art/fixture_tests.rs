//! The production loader over the offline fixture app: custom art wins over
//! cached Steam art, and a missing custom file fails without a Steam fallback.
#![allow(clippy::disallowed_methods)] // test fixtures, not UI code

use std::path::Path;

use crosshook_view_model::profile::editor::ArtKind;

use super::tests::{solid_png, BLUE};
use super::AppCoverArt;
use crate::bridge::fixture::{fixture_app, fixture_session, FixtureApp};
use crate::media::{Cover, CoverFailure, CoverKey, CoverSource, TextureSize};

const RED: [u8; 4] = [200, 30, 20, 255];

/// Writes a solid PNG to `dir/name` and returns its path as a string.
fn write_png(dir: &Path, name: &str, rgba: [u8; 4]) -> String {
    let path = dir.join(name);
    std::fs::write(&path, solid_png(8, 12, rgba)).expect("write");
    path.to_str().expect("utf-8 path").to_owned()
}

/// Seeds a fresh cached Steam cover for app 220 in the fixture's metadata DB.
fn cache_steam_cover(app: &FixtureApp, path: &str) {
    app.app()
        .stores()
        .metadata
        .upsert_game_image(
            "220",
            "cover",
            "steam_cdn",
            path,
            None,
            None,
            Some("image/png"),
            None,
            Some("9999-12-31T00:00:00+00:00"),
        )
        .expect("seed cache row");
}

fn load(loader: &AppCoverArt, custom: Option<&str>) -> Result<Cover, CoverFailure> {
    let key =
        CoverKey::for_art("220", custom, ArtKind::Cover, TextureSize::new(4, 6)).expect("art key");
    gpui::block_on(loader.load(key))
}

fn colour(result: Result<Cover, CoverFailure>) -> [u8; 3] {
    let colour = result.expect("cover loads").colour.expect("opaque art");
    [colour.r, colour.g, colour.b]
}

/// Custom art wins over the cached Steam art of the same app (Classic's
/// `useGameCoverArt`), through the production loader over the offline
/// fixture app.
#[test]
fn custom_art_wins_over_cached_steam_art() {
    let app = fixture_app().expect("fixture app");
    let dir = tempfile::tempdir().expect("tempdir");
    cache_steam_cover(&app, &write_png(dir.path(), "steam.png", RED));
    let custom = write_png(dir.path(), "custom.png", BLUE);
    let loader = AppCoverArt::new(fixture_session(&app).with_synchronous_worker_results());

    assert_eq!(colour(load(&loader, None)), [RED[0], RED[1], RED[2]]);
    assert_eq!(
        colour(load(&loader, Some(&custom))),
        [BLUE[0], BLUE[1], BLUE[2]]
    );
}

/// A custom file that is gone shows the placeholder (a path-free `Read`
/// failure, which the cover store logs once per file) rather than falling
/// back to the Steam art.
#[test]
fn a_missing_custom_file_fails_without_a_steam_fallback() {
    let app = fixture_app().expect("fixture app");
    let dir = tempfile::tempdir().expect("tempdir");
    cache_steam_cover(&app, &write_png(dir.path(), "steam.png", RED));
    let gone = dir.path().join("gone-custom.png");
    let loader = AppCoverArt::new(fixture_session(&app).with_synchronous_worker_results());

    let result = load(&loader, gone.to_str());
    assert!(
        matches!(&result, Err(CoverFailure::Read(message)) if !message.contains("gone-custom")),
        "{result:?}"
    );
}
