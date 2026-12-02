//! Ported screens. Each screen owns its view state through a
//! `crosshook-view-model` view-model and reaches services only through the
//! bridge's UI-owned API.

pub mod console;
pub mod hero;
pub mod launch;
pub mod library;
pub mod prefix_deps;
pub mod profiles;
pub mod proton_manager;
pub mod settings;
