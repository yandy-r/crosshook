//! Ported screens. Each screen owns its view state through a
//! `crosshook-view-model` view-model and reaches services only through the
//! bridge's UI-owned API.

/// The autosave status chip the autosaved surfaces share.
#[cfg(test)]
pub(crate) mod a11y_names;
pub mod autosave_chip;
pub(crate) mod background_protection;
pub mod community;
pub mod compatibility;
pub mod console;
pub mod discover;
pub(crate) mod env_rows;
pub mod health;
pub mod hero;
pub mod host_tools;
pub mod install;
pub mod launch;
pub(crate) mod launch_draft_rows;
pub mod library;
pub mod nag_board;
pub(crate) mod observe;
pub mod onboarding;
pub mod prefix_deps;
pub mod profiles;
pub mod proton_manager;
pub mod settings;
pub(crate) mod umu_coverage;
