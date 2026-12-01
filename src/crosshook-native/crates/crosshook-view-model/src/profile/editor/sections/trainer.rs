//! Trainer section: path, offline-scoring type, loading mode, prefix
//! dependencies, network isolation and the trainer gamescope switch
//! (`TrainerSection.tsx`, `PrefixDependencyEditor.tsx`, the Hero editor's
//! trainer gamescope panel). Hidden for native launches.

use super::super::fields::ProfileField;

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
    /// Whether trainer gamescope is on, as Classic shows it: the trainer's
    /// own config, or one generated from an enabled game config.
    pub gamescope_enabled: bool,
    /// Whether the shown trainer gamescope config is generated from the game
    /// config (not a field; drives the derived-config notice).
    pub gamescope_from_game: bool,
}

impl Default for TrainerDraft {
    fn default() -> Self {
        Self {
            path: String::new(),
            trainer_type: UNKNOWN_TRAINER_TYPE.to_owned(),
            loading_mode: TrainerLoadingMode::default(),
            required_protontricks: Vec::new(),
            network_isolation: true,
            gamescope_enabled: false,
            gamescope_from_game: false,
        }
    }
}

/// Catalog id of the fallback trainer type.
pub const UNKNOWN_TRAINER_TYPE: &str = "unknown";

impl TrainerDraft {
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
