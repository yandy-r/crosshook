//! The install review step (YAN-901): what a successful installer leaves
//! for the user to confirm — the discovered executable candidates, the
//! final game executable, and the working directory derived from it — and,
//! with the `app` feature, Classic's `mergeInstallGameResultIntoDraft` over
//! `GameProfile` ([`merge_install_game_result_into_draft`]).
//!
//! Parity oracle: `components/install/InstallReviewSummary.tsx`,
//! `InstallGamePanel.tsx` (`createCandidateOptions`,
//! `setInstalledExecutablePath`) and
//! `components/install/mergeInstallGameResultIntoDraft.ts`.
//!
//! The review is pure: it holds the two profile fields it edits as text and
//! never looks at a path (the backend's `installed_game_executable_path_*`
//! validation stays authoritative on a retry). Everything here is
//! runtime-only.

#[cfg(feature = "app")]
mod app;
#[cfg(test)]
mod tests;

#[cfg(feature = "app")]
pub use app::{apply_review_draft, merge_install_game_result_into_draft, review_draft};

/// The text of a missing final executable at the save gate (Classic's
/// wizard gate names "Game executable path"; the install result always asks
/// for the confirmation).
pub const MISSING_EXECUTABLE: &str =
    "The final game executable path is required before the profile can be saved.";

/// The fallback name of a candidate without one (Classic
/// `fileNameFromPath`).
pub const UNNAMED_EXECUTABLE: &str = "Unnamed executable";

/// One discovered executable (Classic `InstallGameExecutableCandidate`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallCandidate {
    /// The executable's path.
    pub path: String,
    /// Its position in the backend's list.
    pub index: usize,
    /// The first candidate is the backend's recommendation.
    pub is_recommended: bool,
}

/// Classic `createCandidateOptions`: the backend's candidates in order, the
/// first one recommended.
#[must_use]
pub fn candidates_from_paths(paths: &[String]) -> Vec<InstallCandidate> {
    paths
        .iter()
        .enumerate()
        .map(|(index, path)| InstallCandidate {
            path: path.clone(),
            index,
            is_recommended: index == 0,
        })
        .collect()
}

/// Classic `fileNameFromPath`: the last `/`- or `\`-separated segment of
/// the trimmed path, or the whole trimmed path when it has no separator, or
/// `fallback` when blank.
#[must_use]
pub fn file_name_from_path<'a>(path: &'a str, fallback: &'a str) -> &'a str {
    let normalized = path.trim();
    let name = normalized
        .rsplit(['/', '\\'])
        .next()
        .filter(|segment| !segment.is_empty())
        .unwrap_or(normalized);
    if name.is_empty() {
        fallback
    } else {
        name
    }
}

/// The candidate's label: its file name, with ` (recommended)` on the first
/// one (Classic `candidateLabel`).
#[must_use]
pub fn candidate_label(candidate: &InstallCandidate) -> String {
    let name = file_name_from_path(&candidate.path, UNNAMED_EXECUTABLE);
    if candidate.is_recommended {
        format!("{name} (recommended)")
    } else {
        name.to_owned()
    }
}

/// Classic `parentDirectory`: the directory part of a trimmed path, reading
/// `\` as a separator too. Empty for a bare name, for a root-level path
/// (`/game.exe`) and for blank input, exactly as Classic returns.
#[must_use]
pub fn parent_directory(path: &str) -> &str {
    let normalized = path.trim();
    match normalized
        .as_bytes()
        .iter()
        .rposition(|byte| *byte == b'/' || *byte == b'\\')
    {
        // Index 0 is a root-level path; Classic returns "" for it.
        Some(index) if index > 0 => &normalized[..index],
        _ => "",
    }
}

/// The two profile fields the review step edits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReviewDraft {
    /// The confirmed final game executable (`game.executable_path`).
    pub executable_path: String,
    /// Its parent directory (`runtime.working_directory`) unless edited.
    pub working_directory: String,
}

impl ReviewDraft {
    /// Classic `setInstalledExecutablePath`: sets the path and, when it is
    /// not blank, derives the working directory from it. A blank path keeps
    /// the directory.
    pub fn set_executable_path(&mut self, path: impl Into<String>) {
        let path = path.into();
        self.working_directory = if path.trim().is_empty() {
            self.working_directory.clone()
        } else {
            parent_directory(&path).to_owned()
        };
        self.executable_path = path;
    }
}

/// The review step's state: the draft, what the install produced (the dirty
/// baseline), the candidates and the final-executable error.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallReview {
    draft: ReviewDraft,
    produced: ReviewDraft,
    candidates: Vec<InstallCandidate>,
    field_error: Option<String>,
}

impl InstallReview {
    /// An empty review: nothing was installed, the draft is blank and clean.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// The review of a finished install: the draft starts as the generated
    /// profile's `game.executable_path` and `runtime.working_directory`, and
    /// the candidates are the backend's in order.
    #[must_use]
    pub fn new(
        executable_path: impl Into<String>,
        working_directory: impl Into<String>,
        candidates: &[String],
    ) -> Self {
        let produced = ReviewDraft {
            executable_path: executable_path.into(),
            working_directory: working_directory.into(),
        };
        Self {
            draft: produced.clone(),
            produced,
            candidates: candidates_from_paths(candidates),
            field_error: None,
        }
    }

    /// The current draft (what a save would write).
    #[must_use]
    pub fn draft(&self) -> &ReviewDraft {
        &self.draft
    }

    /// What the install produced, before any edit.
    #[must_use]
    pub fn produced(&self) -> &ReviewDraft {
        &self.produced
    }

    /// The final game executable as edited.
    #[must_use]
    pub fn executable_path(&self) -> &str {
        &self.draft.executable_path
    }

    /// The working directory as edited or derived.
    #[must_use]
    pub fn working_directory(&self) -> &str {
        &self.draft.working_directory
    }

    /// The discovered candidates, the first one recommended.
    #[must_use]
    pub fn candidates(&self) -> &[InstallCandidate] {
        &self.candidates
    }

    /// The candidate the draft selects: the one whose path equals the final
    /// executable, compared trimmed (Classic `isSelected`).
    #[must_use]
    pub fn selected_candidate(&self) -> Option<&InstallCandidate> {
        let current = self.draft.executable_path.trim();
        self.candidates
            .iter()
            .find(|candidate| candidate.path.trim() == current)
    }

    /// Whether the draft differs from what the install produced.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.draft != self.produced
    }

    /// Whether the profile may be handed to the save flow: the final
    /// executable is required, whatever the candidates found.
    #[must_use]
    pub fn can_save(&self) -> bool {
        !self.draft.executable_path.trim().is_empty()
    }

    /// The final-executable field's error, if any.
    #[must_use]
    pub fn field_error(&self) -> Option<&str> {
        self.field_error.as_deref()
    }

    /// Shows or clears the final-executable field's error.
    pub fn set_field_error(&mut self, message: Option<String>) {
        self.field_error = message;
    }

    /// Classic `setInstalledExecutablePath`, with the error cleared.
    pub fn set_executable_path(&mut self, path: impl Into<String>) {
        self.draft.set_executable_path(path);
        self.field_error = None;
    }

    /// Replaces the derived working directory.
    pub fn set_working_directory(&mut self, directory: impl Into<String>) {
        self.draft.working_directory = directory.into();
    }

    /// Selects the candidate at `index` as the final executable; `false`
    /// (and no change) when the index is out of range.
    pub fn select_candidate(&mut self, index: usize) -> bool {
        let Some(path) = self.candidates.get(index).map(|c| c.path.clone()) else {
            return false;
        };
        self.set_executable_path(path);
        true
    }
}
