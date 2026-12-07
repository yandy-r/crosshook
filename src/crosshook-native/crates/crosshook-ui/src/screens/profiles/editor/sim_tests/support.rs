//! Shared fixtures for the headless editor simulator tests.

mod harness;
mod port;

use crosshook_view_model::profile::editor::ProfileField;

use crate::media::Rgb;

pub(super) use harness::{
    action_id, blur, harness, id, leak, persist_current, replace_text, Harness,
};
pub(super) use port::{profile, OverlaysHost, Script};

pub(super) const COVER: ProfileField = ProfileField::CoverArtPath;
pub(super) const APP_ID: &str = "1245620";
/// Dominant colour of automatic (app-id) art.
pub(super) const AUTO: Rgb = Rgb {
    r: 36,
    g: 96,
    b: 188,
};
/// Dominant colour of a custom file: light, so the scrim has to adapt.
pub(super) const CUSTOM: Rgb = Rgb {
    r: 236,
    g: 196,
    b: 86,
};
