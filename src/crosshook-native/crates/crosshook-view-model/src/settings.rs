//! Settings page: [`SettingsPageModel`] and the plain data it works on.

pub mod diagnostics;
pub mod launchers;
pub mod live_lists;
pub mod page;
pub mod page_model;
pub mod page_patch;
pub mod page_vm;
pub mod prefix_storage;
pub mod runtime_services;

pub use page::{
    ContrastChoice, ControllerChoice, DensityChoice, MotionChoice, RendererChoice, RendererSource,
    RunnerChoice, SettingsSection,
};
pub use page_model::{
    PageEffect, PageIntent, RecentFiles, RendererInfo, SaveId, SectionSave, SettingsDraft,
    SettingsEdit, SettingsPatch, SettingsSnapshot,
};
pub use page_vm::SettingsPageModel;

/// Log verbosity choices of the settings select.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LogFilter {
    /// `error`
    Error,
    /// `warn`
    Warn,
    /// `info`
    Info,
    /// `debug`
    Debug,
    /// `trace`
    Trace,
}

impl LogFilter {
    /// Every choice, in display order.
    pub const ALL: &'static [Self] = &[
        Self::Error,
        Self::Warn,
        Self::Info,
        Self::Debug,
        Self::Trace,
    ];

    /// Backend value (`log_filter` setting string).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }

    /// Parses a stored `log_filter` value: trimmed, then one of the
    /// [`as_str`](Self::as_str) names (case-sensitive). Empty is
    /// [`Info`](Self::Info), the backend default. `None` for any other value:
    /// the backend accepts full filter directives (e.g. `crosshook=debug`),
    /// which the select cannot represent.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "" => Some(Self::Info),
            value => Self::ALL
                .iter()
                .copied()
                .find(|filter| filter.as_str() == value),
        }
    }
}

#[cfg(test)]
mod tests;
