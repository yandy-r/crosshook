//! UI-agnostic launch-preview command highlighter.
//!
//! [`highlight_launch_preview`] turns a [`LaunchPreview`] into
//! [`HighlightedSpan`]s tagged with [`CommandHighlightRole`]s that native UI
//! widgets map to theme colors.
//!
//! [`LaunchPreview`]: crate::launch::preview::LaunchPreview

mod preview;

pub use preview::{
    highlight_launch_preview, HighlightedSpan, MAX_PREVIEW_DISPLAY_FIELD_LEN,
    MAX_PREVIEW_FLAG_TOKENS,
};

/// UI-agnostic theme role used by native widgets to color launch-preview spans.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommandHighlightRole {
    /// Comment lines, punctuation, and truncation ellipsis.
    Comment,
    /// Environment variable key or assignment.
    EnvKey,
    /// Quoted string or environment value.
    Value,
    /// Wrapper or executable binary.
    Binary,
    /// Command-line flag.
    Flag,
    /// Steam `%command%` placeholder.
    Placeholder,
    /// Plain argument or whitespace.
    Plain,
}
