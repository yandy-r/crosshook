//! The Steam Options sub-tab's view state: the generated launch options line,
//! the capability advisories above it and the Copy button's label.
//!
//! Parity oracle: React `SteamLaunchOptionsPanel.tsx` and
//! `SteamOptionsTabContent.tsx`. The line itself comes from
//! `crosshook-app`'s `steam_launch_options_command` (core's
//! `build_steam_launch_options_command`), byte for byte.
//!
//! [`SteamOptionsState`] tracks one preview at a time: every change of the
//! inputs starts a new generation, and only the newest result lands. All
//! state is runtime-only.

use crate::ServiceError;

/// Panel heading.
pub const TITLE: &str = "Steam launch options";
/// Intro under the heading (Classic bolds the Steam path and code-formats the
/// method and `%command%`).
pub const INTRO: &str = "Paste this single line into the game's Properties → General → Launch Options in Steam. It matches the same Proton optimization env vars and wrappers as a direct proton_run launch, and must end with %command%, followed by any configured game argv tokens.";
/// The preview while a line is generated.
pub const GENERATING: &str = "Generating…";
/// The preview after a failure.
pub const FAILED_PREVIEW: &str = "—";

/// How long a Copy result label stays before it reads "Copy" again.
pub const COPY_LABEL_HOLD_MS: u64 = 2_000;

/// A host capability as the readiness snapshot reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityStatus {
    /// Capability id (`gamescope`, `mangohud`, `gamemode`, …).
    pub id: String,
    /// Whether it is unavailable on this host.
    pub unavailable: bool,
    /// Why, when the backend says.
    pub rationale: Option<String>,
}

/// What the line is built from, besides the profile's records.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SteamAdvisoryInputs {
    /// `gamescope.enabled` of the profile.
    pub gamescope_enabled: bool,
    /// Enabled launch optimization ids.
    pub enabled_option_ids: Vec<String>,
}

/// Classic's advisory lines: the rationale of each capability the profile
/// uses but the host lacks (gamescope when enabled, MangoHud when
/// `show_mangohud_overlay` is on, GameMode when `use_gamemode` is on), in
/// that order. A capability missing from the snapshot counts as unavailable
/// (Classic's `useCapabilityGate` default) but has no rationale to show.
#[must_use]
pub fn advisories(inputs: &SteamAdvisoryInputs, capabilities: &[CapabilityStatus]) -> Vec<String> {
    let rationale = |id: &str| {
        capabilities
            .iter()
            .find(|capability| capability.id == id)
            .filter(|capability| capability.unavailable)
            .and_then(|capability| capability.rationale.clone())
            // Classic drops a blank rationale.
            .filter(|rationale| !rationale.trim().is_empty())
    };
    let uses = |option: &str| inputs.enabled_option_ids.iter().any(|id| id == option);
    [
        (inputs.gamescope_enabled, "gamescope"),
        (uses("show_mangohud_overlay"), "mangohud"),
        (uses("use_gamemode"), "gamemode"),
    ]
    .into_iter()
    .filter(|(used, _)| *used)
    .filter_map(|(_, id)| rationale(id))
    .collect()
}

/// The Copy button's label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CopyLabel {
    /// Ready.
    #[default]
    Copy,
    /// The line is on the clipboard.
    Copied,
    /// The clipboard refused it.
    Failed,
}

impl CopyLabel {
    /// The text Classic shows.
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::Copy => "Copy",
            Self::Copied => "Copied",
            Self::Failed => "Copy failed",
        }
    }
}

/// One preview result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamPreview {
    /// The launch options line.
    pub line: String,
    /// Advisory lines (see [`advisories`]).
    pub advisories: Vec<String>,
}

/// What the Steam Options tab feeds its state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SteamOptionsIntent {
    /// The inputs changed: a new preview starts ("Generating…"; the last line
    /// stays until the result lands). Emits [`SteamOptionsEffect::Preview`].
    Begin,
    /// The result of preview `generation`; an older one is dropped.
    Finish {
        /// The generation of the [`SteamOptionsEffect::Preview`] it answers.
        generation: u64,
        /// The line and advisories, or why there is none.
        result: Result<SteamPreview, ServiceError>,
    },
    /// No profile shown: everything clears; a running preview and a pending
    /// Copy-label reset no longer apply.
    Clear,
    /// A copy finished (`ok`: the clipboard took it). Emits
    /// [`SteamOptionsEffect::HoldCopyLabel`].
    Copied {
        /// Whether the clipboard took the line.
        ok: bool,
    },
    /// The hold of copy `token` ended; a newer copy keeps its label.
    ResetCopyLabel {
        /// The token of [`SteamOptionsEffect::HoldCopyLabel`].
        token: u64,
    },
}

/// What the tab runs for its state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SteamOptionsEffect {
    /// Compute the preview and answer with [`SteamOptionsIntent::Finish`].
    Preview {
        /// Generation to echo.
        generation: u64,
    },
    /// Wait [`COPY_LABEL_HOLD_MS`], then send [`SteamOptionsIntent::ResetCopyLabel`].
    HoldCopyLabel {
        /// Token to echo.
        token: u64,
    },
}

/// The preview and the Copy label.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SteamOptionsState {
    generation: u64,
    loading: bool,
    line: String,
    advisories: Vec<String>,
    error: Option<String>,
    copy: CopyLabel,
    copy_generation: u64,
}

impl crate::ViewModel for SteamOptionsState {
    type Intent = SteamOptionsIntent;
    type Effect = SteamOptionsEffect;

    fn reduce(&mut self, intent: SteamOptionsIntent) -> Vec<SteamOptionsEffect> {
        match intent {
            SteamOptionsIntent::Begin => {
                return vec![SteamOptionsEffect::Preview {
                    generation: self.begin(),
                }]
            }
            SteamOptionsIntent::Finish { generation, result } => self.finish(generation, result),
            SteamOptionsIntent::Clear => self.clear(),
            SteamOptionsIntent::Copied { ok } => {
                return vec![SteamOptionsEffect::HoldCopyLabel {
                    token: self.copied(ok),
                }]
            }
            SteamOptionsIntent::ResetCopyLabel { token } => self.reset_copy_label(token),
        }
        Vec::new()
    }
}

impl SteamOptionsState {
    fn begin(&mut self) -> u64 {
        self.generation += 1;
        self.loading = true;
        self.error = None;
        self.generation
    }

    fn clear(&mut self) {
        let generation = self.generation + 1;
        let copy_generation = self.copy_generation + 1;
        *self = Self {
            generation,
            copy_generation,
            ..Self::default()
        };
    }

    fn finish(&mut self, generation: u64, result: Result<SteamPreview, ServiceError>) {
        if generation != self.generation {
            return;
        }
        self.loading = false;
        match result {
            Ok(preview) => {
                self.line = preview.line;
                self.advisories = preview.advisories;
                self.error = None;
            }
            Err(error) => {
                // No advisory of an older line stays next to the failure.
                self.line.clear();
                self.advisories.clear();
                self.error = Some(error.message);
            }
        }
    }

    /// The preview text: "Generating…", "—" after a failure, else the line.
    #[must_use]
    pub fn preview_text(&self) -> &str {
        if self.loading {
            GENERATING
        } else if self.error.is_some() {
            FAILED_PREVIEW
        } else {
            &self.line
        }
    }

    /// The line to copy, while one is ready.
    #[must_use]
    pub fn copyable(&self) -> Option<&str> {
        (!self.loading && !self.line.trim().is_empty()).then_some(self.line.as_str())
    }

    /// Whether a preview is running.
    #[must_use]
    pub const fn is_loading(&self) -> bool {
        self.loading
    }

    /// The failure banner text, if the last preview failed.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The advisory lines of the last preview.
    #[must_use]
    pub fn advisories(&self) -> &[String] {
        &self.advisories
    }

    /// The Copy button's label.
    #[must_use]
    pub const fn copy_label(&self) -> CopyLabel {
        self.copy
    }

    fn copied(&mut self, ok: bool) -> u64 {
        self.copy = if ok {
            CopyLabel::Copied
        } else {
            CopyLabel::Failed
        };
        self.copy_generation += 1;
        self.copy_generation
    }

    fn reset_copy_label(&mut self, token: u64) {
        if token == self.copy_generation {
            self.copy = CopyLabel::Copy;
        }
    }
}

#[cfg(test)]
mod tests;
