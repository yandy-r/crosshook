//! Per-section draft values. Each section owns its fields' text access and
//! change detection; [`super::ProfileDraft`] dispatches by
//! [`super::ProfileField::section`].

pub mod identity;
pub mod media;
pub mod runtime;
pub mod trainer;

pub use identity::IdentityDraft;
pub use media::{art_source, ArtKind, ArtSource, MediaDraft};
pub use runtime::{RuntimeDraft, UmuPreference};
pub use trainer::{TrainerDraft, TrainerGamescopeDisplay, TrainerLoadingMode};
