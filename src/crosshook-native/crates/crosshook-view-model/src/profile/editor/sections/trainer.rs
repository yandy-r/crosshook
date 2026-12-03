//! Trainer section: path, offline-scoring type, loading mode, prefix
//! dependencies, network isolation and the trainer gamescope config
//! (`TrainerSection.tsx`, `PrefixDependencyEditor.tsx`, the Hero editor's
//! trainer gamescope panel). Hidden for native launches.

use super::super::fields::ProfileField;
use crate::launch::options::GamescopeRecord;

/// How the trainer is loaded (`trainer.loading_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TrainerLoadingMode {
    /// `source_directory`
    #[default]
    SourceDirectory,
    /// `copy_to_prefix`
    CopyToPrefix,
}

impl TrainerLoadingMode {
    /// Every value, in Classic's option order.
    pub const ALL: &'static [Self] = &[Self::SourceDirectory, Self::CopyToPrefix];

    /// Backend value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SourceDirectory => "source_directory",
            Self::CopyToPrefix => "copy_to_prefix",
        }
    }

    /// Option label.
    pub fn label(self) -> &'static str {
        match self {
            Self::SourceDirectory => "Run from current directory",
            Self::CopyToPrefix => "Copy into prefix",
        }
    }
}

/// Trainer values as the inputs hold them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrainerDraft {
    /// `trainer.path`.
    pub path: String,
    /// `trainer.trainer_type` catalog id (`"unknown"` when unset).
    pub trainer_type: String,
    /// `trainer.loading_mode`.
    pub loading_mode: TrainerLoadingMode,
    /// `trainer.required_protontricks`, in declaration order.
    pub required_protontricks: Vec<String>,
    /// `launch.network_isolation` (defaults to `true`).
    pub network_isolation: bool,
    /// `launch.trainer_gamescope` as stored, or as the panel last wrote it
    /// (Classic's `onChange` replaces it with the shown config plus the
    /// edit). It only counts while enabled.
    pub gamescope: GamescopeRecord,
    /// `launch.gamescope` as loaded (not a field, never written here): what
    /// a disabled trainer config is generated from.
    pub game_gamescope: GamescopeRecord,
}

/// The trainer gamescope config the panel shows (Classic
/// `resolveTrainerGamescopeForDisplay`). Built by
/// `trainer_gamescope_display` (`app` feature) from core's
/// `LaunchSection::resolved_trainer_gamescope`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrainerGamescopeDisplay {
    /// The effective config.
    pub config: GamescopeRecord,
    /// Generated from the game config (`isGeneratedFromGame`).
    pub from_game: bool,
}

impl Default for TrainerDraft {
    fn default() -> Self {
        Self {
            path: String::new(),
            trainer_type: UNKNOWN_TRAINER_TYPE.to_owned(),
            loading_mode: TrainerLoadingMode::default(),
            required_protontricks: Vec::new(),
            network_isolation: true,
            gamescope: GamescopeRecord::default(),
            game_gamescope: GamescopeRecord::default(),
        }
    }
}

/// Catalog id of the fallback trainer type.
pub const UNKNOWN_TRAINER_TYPE: &str = "unknown";

impl TrainerDraft {
    /// Whether the shown trainer gamescope config is generated from the game
    /// config: the trainer's own is off and the game's is on, the one case
    /// core's resolver derives a windowed copy of the game config.
    pub fn gamescope_from_game(&self) -> bool {
        !self.gamescope.enabled && self.game_gamescope.enabled
    }

    /// Text of `field`, or `None` when it is not a trainer text field.
    pub fn text(&self, field: ProfileField) -> Option<&str> {
        match field {
            ProfileField::TrainerPath => Some(&self.path),
            _ => None,
        }
    }

    /// Mutable text of `field`, or `None` when it is not a trainer text field.
    pub fn text_mut(&mut self, field: ProfileField) -> Option<&mut String> {
        match field {
            ProfileField::TrainerPath => Some(&mut self.path),
            _ => None,
        }
    }
}
