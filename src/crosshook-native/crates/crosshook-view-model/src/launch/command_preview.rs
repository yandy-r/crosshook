//! The highlighted launch command of the preview modal (Classic `HighlightedCommandBlock`): a
//! comment line naming the method and executable, the profile's custom environment, the
//! wrappers, the Proton runner, the executable and up to eight flags of the effective command.
//!
//! Data only: the bridge builds the tokens with core's `highlight_launch_preview`, the one Rust
//! port of Classic's `commandTokens`, and maps its roles to [`TokenTone`]s. Runtime-only.

/// How a token is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenTone {
    /// Comments and separators.
    Comment,
    /// An environment variable name.
    EnvKey,
    /// A quoted value.
    Value,
    /// A program path.
    Binary,
    /// A flag or the `run` verb.
    Flag,
}

/// One piece of the highlighted command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandToken {
    /// The text, drawn as is.
    pub text: String,
    /// Its style.
    pub tone: TokenTone,
}
