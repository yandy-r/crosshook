//! Version correlation data: the status, its badge, the snapshot detail and
//! the manual trainer-version rule.

use std::fmt::Write as _;

/// A version correlation status (core `VersionCorrelationStatus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VersionStatus {
    /// Build and trainer match the snapshot (or the change was acknowledged).
    Matched,
    /// The game build changed.
    GameUpdated,
    /// The trainer file changed.
    TrainerChanged,
    /// Both changed.
    BothChanged,
    /// Steam is updating the game.
    UpdateInProgress,
    /// No snapshot recorded yet.
    Untracked,
    /// The status could not be determined.
    Unknown,
}

impl VersionStatus {
    /// Parses the wire value (`game_updated`, …); `None` for anything else.
    pub fn parse(wire: &str) -> Option<Self> {
        Some(match wire {
            "matched" => Self::Matched,
            "game_updated" => Self::GameUpdated,
            "trainer_changed" => Self::TrainerChanged,
            "both_changed" => Self::BothChanged,
            "update_in_progress" => Self::UpdateInProgress,
            "untracked" => Self::Untracked,
            "unknown" => Self::Unknown,
            _ => return None,
        })
    }

    /// The label Classic's `getVersionStatusLabel` shows.
    pub fn label(self) -> &'static str {
        match self {
            Self::Matched => "Matched",
            Self::GameUpdated => "Game Updated",
            Self::TrainerChanged => "Trainer Changed",
            Self::BothChanged => "Both Changed",
            Self::UpdateInProgress => "Updating",
            Self::Untracked => "Untracked",
            Self::Unknown => "Unknown",
        }
    }

    /// The badge kind of this status.
    pub fn badge(self) -> VersionBadge {
        match self {
            Self::Matched => VersionBadge::Match,
            Self::GameUpdated | Self::TrainerChanged | Self::BothChanged => VersionBadge::Mismatch,
            Self::UpdateInProgress | Self::Untracked | Self::Unknown => VersionBadge::Unknown,
        }
    }

    /// Whether this status is a change the user can acknowledge (Classic
    /// `VERSION_MISMATCH_STATUSES`).
    pub fn is_mismatch(self) -> bool {
        self.badge() == VersionBadge::Mismatch
    }
}

/// The three badge kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VersionBadge {
    /// Versions match.
    Match,
    /// The game or trainer changed since the snapshot.
    Mismatch,
    /// Not tracked, updating or undetermined.
    Unknown,
}

impl VersionBadge {
    /// The accessible name of the badge kind.
    pub fn label(self) -> &'static str {
        match self {
            Self::Match => "Versions match",
            Self::Mismatch => "Version mismatch",
            Self::Unknown => "Version unknown",
        }
    }
}

/// The latest recorded snapshot of a profile (`VersionSnapshotInfo`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionSnapshot {
    /// Steam app id.
    pub steam_app_id: String,
    /// Steam build id when the snapshot was recorded.
    pub steam_build_id: Option<String>,
    /// Trainer version (recorded at launch or set by hand).
    pub trainer_version: Option<String>,
    /// Trainer file SHA-256 when the snapshot was recorded.
    pub trainer_file_hash: Option<String>,
    /// Human-entered game version.
    pub human_game_ver: Option<String>,
    /// Status stored with the snapshot (acknowledging sets it to `Matched`).
    pub status: VersionStatus,
    /// When the snapshot was recorded.
    pub checked_at: String,
}

/// One version check (`VersionCheckResult`): the live manifest against the
/// latest snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionCheck {
    /// Build id in the live Steam manifest.
    pub current_build_id: Option<String>,
    /// Latest recorded snapshot.
    pub snapshot: Option<VersionSnapshot>,
    /// Status computed from the live manifest and trainer file.
    pub live_status: VersionStatus,
}

impl VersionCheck {
    /// The status the badge shows. A snapshot's stored status wins, as in
    /// Classic (the health metadata's `version_status`), so an acknowledged
    /// change stays cleared; a running Steam update, or no snapshot at all,
    /// shows the live status.
    pub fn status(&self) -> VersionStatus {
        match (&self.snapshot, self.live_status) {
            (_, VersionStatus::UpdateInProgress) => VersionStatus::UpdateInProgress,
            (Some(snapshot), _) => snapshot.status,
            (None, live) => live,
        }
    }

    /// A change the live check found that the stored snapshot does not show
    /// yet (its status still reads as matched, for example after the game
    /// updated since the last launch). The next launch records it.
    pub fn unrecorded_change(&self) -> Option<VersionStatus> {
        let snapshot = self.snapshot.as_ref()?;
        (snapshot.status == VersionStatus::Matched && self.live_status.is_mismatch())
            .then_some(self.live_status)
    }

    /// The snapshot details as plain text, for Copy.
    pub fn details_text(&self, profile: &str) -> String {
        let mut text = String::new();
        let _ = writeln!(text, "Profile: {profile}");
        let _ = writeln!(text, "Version status: {}", self.status().label());
        let _ = writeln!(
            text,
            "Current game build ID: {}",
            or_dash(self.current_build_id.as_deref())
        );
        match &self.snapshot {
            Some(snapshot) => {
                let _ = writeln!(
                    text,
                    "Steam app ID: {}",
                    or_dash(Some(&snapshot.steam_app_id))
                );
                let _ = writeln!(
                    text,
                    "Recorded game build ID: {}",
                    or_dash(snapshot.steam_build_id.as_deref())
                );
                let _ = writeln!(
                    text,
                    "Trainer version: {}",
                    or_dash(snapshot.trainer_version.as_deref())
                );
                let _ = writeln!(
                    text,
                    "Trainer SHA-256: {}",
                    or_dash(snapshot.trainer_file_hash.as_deref())
                );
                let _ = write!(text, "Recorded: {}", or_dash(Some(&snapshot.checked_at)));
            }
            None => {
                let _ = write!(text, "No version snapshot recorded yet.");
            }
        }
        text
    }
}

/// `value` trimmed, or an em dash when it is missing or blank.
pub fn or_dash(value: Option<&str>) -> &str {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or("—")
}

/// Longest trainer version a user may record, in characters. Mirrors
/// `crosshook_app::services::version::MAX_TRAINER_VERSION_CHARS`, which the
/// service enforces again (a bridge test keeps the two in step).
pub const MAX_TRAINER_VERSION_CHARS: usize = 64;

/// Trims a manually entered trainer version and checks it the way the
/// version service does: not empty, at most [`MAX_TRAINER_VERSION_CHARS`]
/// characters, no control characters.
///
/// # Errors
/// The message to show under the field.
pub fn validate_trainer_version(raw: &str) -> Result<String, String> {
    let version = raw.trim();
    if version.is_empty() {
        return Err("Enter a trainer version.".to_owned());
    }
    if version.chars().count() > MAX_TRAINER_VERSION_CHARS {
        return Err(format!(
            "Use {MAX_TRAINER_VERSION_CHARS} characters or fewer."
        ));
    }
    if version.chars().any(char::is_control) {
        return Err("Remove line breaks and other control characters.".to_owned());
    }
    Ok(version.to_owned())
}
