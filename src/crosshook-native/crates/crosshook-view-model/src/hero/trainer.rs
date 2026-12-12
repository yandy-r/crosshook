//! Hero Trainer tab data: the trainer summary, the stored injection
//! configuration, the loaded-DLL hook declarations and the injection-log
//! tail (Classic `HeroDetailTrainerTab.tsx`, `InjectionConfigPanel.tsx`,
//! `LoadedDllHookListPanel.tsx`, `InjectionLogTail.tsx` and
//! `useHeroTrainerAutosave.ts`).
//!
//! Storage boundary: the trainer and injection fields are profile TOML
//! through `ProfileWriter` (the autosave machine's `Trainer` section);
//! the tail is runtime-only and never persisted. The tail keeps at most
//! [`MAX_TAIL_ROWS`] rows, as Classic's `InjectionLogTail` does
//! (`MAX_INJECTION_LOG_ROWS`).

use std::collections::VecDeque;

use crate::file_dialog::RecentList;
use crate::library::SessionKind;
use crate::profile::editor::{FileFilter, PickerSpec, PickerTarget, TrainerLoadingMode};

/// Most injection rows the tail keeps (Classic cap).
pub const MAX_TAIL_ROWS: usize = 200;

/// Injection method (`injection.method`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum InjectionMethod {
    /// No injection.
    #[default]
    Disabled,
    /// `LoadLibrary`.
    LoadLibrary,
    /// Manual map.
    ManualMap,
}

impl InjectionMethod {
    /// Every value, in Classic's option order.
    pub const ALL: &'static [Self] = &[Self::Disabled, Self::LoadLibrary, Self::ManualMap];

    /// TOML value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::LoadLibrary => "load_library",
            Self::ManualMap => "manual_map",
        }
    }

    /// Option label (Classic).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Disabled => "Disabled",
            Self::LoadLibrary => "LoadLibrary",
            Self::ManualMap => "Manual map",
        }
    }

    /// The method with this TOML value, if any.
    #[must_use]
    pub fn from_value(value: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|m| m.as_str() == value)
    }
}

/// When a stored hook would be eligible (`injection.stage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum InjectionStage {
    /// At trainer launch.
    #[default]
    TrainerLaunch,
    /// When the game process is ready.
    GameProcessReady,
    /// Only manually.
    Manual,
}

impl InjectionStage {
    /// Every value, in Classic's option order.
    pub const ALL: &'static [Self] = &[Self::TrainerLaunch, Self::GameProcessReady, Self::Manual];

    /// TOML value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TrainerLaunch => "trainer_launch",
            Self::GameProcessReady => "game_process_ready",
            Self::Manual => "manual",
        }
    }

    /// Option label (Classic).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::TrainerLaunch => "Trainer launch",
            Self::GameProcessReady => "Game process ready",
            Self::Manual => "Manual",
        }
    }

    /// The stage with this TOML value, if any.
    #[must_use]
    pub fn from_value(value: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|s| s.as_str() == value)
    }
}

/// Stored behaviour on a future runtime failure (`injection.fallback`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum InjectionFallback {
    /// Warn and continue.
    #[default]
    WarnAndContinue,
    /// Disable the hook.
    DisableHook,
    /// Abort the launch.
    AbortLaunch,
}

impl InjectionFallback {
    /// Every value, in Classic's option order.
    pub const ALL: &'static [Self] = &[Self::WarnAndContinue, Self::DisableHook, Self::AbortLaunch];

    /// TOML value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WarnAndContinue => "warn_and_continue",
            Self::DisableHook => "disable_hook",
            Self::AbortLaunch => "abort_launch",
        }
    }

    /// Option label (Classic).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::WarnAndContinue => "Warn and continue",
            Self::DisableHook => "Disable hook",
            Self::AbortLaunch => "Abort launch",
        }
    }

    /// The fallback with this TOML value, if any.
    #[must_use]
    pub fn from_value(value: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|f| f.as_str() == value)
    }
}

/// The Browse chooser of a DLL hook's path: one `.dll` file, remembered in
/// the DLL recent-files list.
pub const DLL_PICKER: PickerSpec = PickerSpec {
    title: "Select DLL",
    target: PickerTarget::File {
        filter: Some(FileFilter {
            name: "DLL",
            extensions: &["dll"],
            mime_types: &[],
        }),
    },
    recent: Some(RecentList::Dll),
};

/// One declared DLL hook (`injection.loaded_hooks` entry).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedDllHook {
    /// Stable id (client-minted at attach time).
    pub id: String,
    /// Display name.
    pub name: String,
    /// DLL path; may be empty until set.
    pub path: String,
    /// Whether the hook is enabled.
    pub enabled: bool,
}

impl LoadedDllHook {
    /// Whether this row cannot be edited as-is (blank id, or a NUL in the
    /// name or path), as Classic's `isInvalidHook` checks.
    #[must_use]
    pub fn is_invalid(&self) -> bool {
        self.id.trim().is_empty() || self.name.contains('\0') || self.path.contains('\0')
    }

    /// Whether a non-empty path not ending in `.dll` should show the hint
    /// (Classic `hasDllExtensionHint`).
    #[must_use]
    pub fn has_dll_hint(&self) -> bool {
        let trimmed = self.path.trim();
        !trimmed.is_empty() && !trimmed.to_lowercase().ends_with(".dll")
    }
}

/// The stored injection configuration (the editor model; the legacy
/// `dll_paths` / `inject_on_launch` mirrors are derived, never edited).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InjectionConfig {
    /// Declared hooks, in declaration order.
    pub loaded_hooks: Vec<LoadedDllHook>,
    /// Stored method.
    pub method: InjectionMethod,
    /// Stored stage.
    pub stage: InjectionStage,
    /// Stored wait budget in milliseconds (`0` means no wait).
    pub timeout_ms: u64,
    /// Stored fallback.
    pub fallback: InjectionFallback,
}

impl InjectionConfig {
    /// The legacy mirrors of `loaded_hooks`, as Classic's
    /// `syncLegacyInjectionMirrors` writes them.
    #[must_use]
    pub fn legacy_mirrors(&self) -> (Vec<String>, Vec<bool>) {
        (
            self.loaded_hooks
                .iter()
                .map(|hook| hook.path.clone())
                .collect(),
            self.loaded_hooks.iter().map(|hook| hook.enabled).collect(),
        )
    }
}

/// Trainer values the Trainer tab edits, mirroring the M2-04 trainer
/// section's fields the issue names (path, type, loading mode, trainer
/// gamescope) plus the injection configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrainerDraft {
    /// `trainer.path`.
    pub trainer_path: String,
    /// `trainer.trainer_type` catalog id (`"unknown"` when unset).
    pub trainer_type: String,
    /// `trainer.loading_mode`.
    pub loading_mode: TrainerLoadingMode,
    /// Whether trainer gamescope is on, as shown (the trainer's own
    /// config, or one generated from an enabled game config).
    pub gamescope_enabled: bool,
    /// Whether the shown gamescope config is generated from the game
    /// config (display only; drives the derived-config notice).
    pub gamescope_from_game: bool,
    /// The stored injection configuration.
    pub injection: InjectionConfig,
}

impl Default for TrainerDraft {
    fn default() -> Self {
        Self {
            trainer_path: String::new(),
            trainer_type: crate::profile::editor::sections::trainer::UNKNOWN_TRAINER_TYPE
                .to_owned(),
            loading_mode: TrainerLoadingMode::default(),
            gamescope_enabled: false,
            gamescope_from_game: false,
            injection: InjectionConfig::default(),
        }
    }
}

/// Severity of one injection-tail row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InjectionLevel {
    /// Informational progress.
    Info,
    /// Recoverable problem.
    Warning,
    /// Failure.
    Error,
}

impl InjectionLevel {
    /// Display label (Classic `levelLabel`).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Info => "Info",
            Self::Warning => "Warning",
            Self::Error => "Error",
        }
    }
}

/// Origin of one injection-tail row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InjectionSource {
    /// The trainer program itself.
    Trainer,
    /// The injection step.
    Injection,
    /// The runtime or launcher.
    Runtime,
}

impl InjectionSource {
    /// Display text, as Classic renders the source value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Trainer => "trainer",
            Self::Injection => "injection",
            Self::Runtime => "runtime",
        }
    }
}

/// One injection-log row, as the launch service publishes it (the native
/// form of Classic's `InjectionLogEvent`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InjectionRow {
    /// Tail-local sequence number, assigned on acceptance; never reused.
    pub id: u64,
    /// RFC 3339 timestamp from the service.
    pub timestamp: String,
    /// Profile the row belongs to (trimmed by the service).
    pub profile_name: String,
    /// Session that produced the row.
    pub session_id: String,
    /// Kind of that session.
    pub session_kind: SessionKind,
    /// Row severity.
    pub level: InjectionLevel,
    /// Row origin.
    pub source: InjectionSource,
    /// Sanitized message text.
    pub message: String,
    /// Hook the row is about, when it names one.
    pub hook_name: Option<String>,
    /// Whether the row reports an unsupported runtime.
    pub unsupported_runtime: bool,
}

impl InjectionRow {
    /// The one-line text the tail's log view shows and copies for this
    /// row: time, level, source, hook and message, with the stored-only
    /// note appended for unsupported rows.
    #[must_use]
    pub fn line_text(&self) -> String {
        let mut text = format!(
            "{} {} {}{} {}",
            format_time(&self.timestamp),
            self.level.label(),
            self.source.as_str(),
            self.hook_name
                .as_deref()
                .map(|name| format!(" {name}"))
                .unwrap_or_default(),
            self.message,
        );
        if self.unsupported_runtime {
            text.push_str(" — Stored configuration only; no DLL injection engine ran.");
        }
        text
    }
}

/// `HH:MM:SS` from an RFC 3339 timestamp, or the value itself when it does
/// not parse as one (Classic `formatTimestamp` falls back the same way).
#[must_use]
pub fn format_time(timestamp: &str) -> String {
    // RFC 3339: `2026-06-05T12:00:00.000Z` — the time is after `T`.
    let Some((_, rest)) = timestamp.split_once('T') else {
        return timestamp.to_owned();
    };
    let time: String = rest.chars().take(8).collect();
    if time.len() == 8
        && time.as_bytes().get(2) == Some(&b':')
        && time.as_bytes().get(5) == Some(&b':')
    {
        time
    } else {
        timestamp.to_owned()
    }
}

/// Classic `clampTimeout`: a non-numeric or negative value becomes `0`.
#[must_use]
pub fn clamp_timeout(value: &str) -> u64 {
    match value.trim().parse::<i64>() {
        Ok(parsed) if parsed >= 0 => u64::try_from(parsed).unwrap_or(0),
        _ => 0,
    }
}

/// Scope a tail accepts rows for (Classic `InjectionLogTailProps`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TailScope {
    /// Displayed profile name; blank accepts any profile.
    pub profile_name: String,
    /// Trainer session id; `None` accepts any session (the retained
    /// tail after the session ends).
    pub session_id: Option<String>,
    /// Session kind; `None` accepts either kind.
    pub session_kind: Option<SessionKind>,
}

/// The injection tail: the newest [`MAX_TAIL_ROWS`] accepted rows,
/// oldest first. Runtime-only.
#[derive(Debug, Clone, Default)]
pub struct TrainerTail {
    rows: VecDeque<InjectionRow>,
    next_id: u64,
}

impl TrainerTail {
    /// An empty tail.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Kept rows, oldest first.
    #[must_use]
    pub fn rows(&self) -> &VecDeque<InjectionRow> {
        &self.rows
    }

    /// Number of kept rows.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether no row is kept.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Keeps only the rows of `profile`, in order. A tab that learns its
    /// profile after rows arrived (it was fed before it was first shown)
    /// keeps that profile's rows instead of dropping them.
    pub fn retain_profile(&mut self, profile: &str) {
        let profile = profile.trim();
        self.rows.retain(|row| row.profile_name.trim() == profile);
    }

    /// Whether `row` (without an assigned id) falls in `scope`, as
    /// Classic's `eventMatchesScope` decides.
    #[must_use]
    pub fn accepts(scope: &TailScope, row: &InjectionRow) -> bool {
        let expected = scope.profile_name.trim();
        if !expected.is_empty() && row.profile_name.trim() != expected {
            return false;
        }
        if let Some(session_id) = &scope.session_id {
            if &row.session_id != session_id {
                return false;
            }
        }
        if let Some(kind) = scope.session_kind {
            if row.session_kind != kind {
                return false;
            }
        }
        true
    }

    /// Appends `row` when it falls in `scope`, evicting the oldest rows
    /// past the cap. Returns whether the row was kept. The row's `id` is
    /// replaced with the next sequence number.
    pub fn push(&mut self, scope: &TailScope, mut row: InjectionRow) -> bool {
        if !Self::accepts(scope, &row) {
            return false;
        }
        row.id = self.next_id;
        self.next_id += 1;
        self.rows.push_back(row);
        while self.rows.len() > MAX_TAIL_ROWS {
            self.rows.pop_front();
        }
        true
    }
}

#[cfg(test)]
mod tests;
