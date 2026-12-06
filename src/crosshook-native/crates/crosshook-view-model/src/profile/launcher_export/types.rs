//! The launcher export panel's plain data.

/// What the panel shows for the open profile and launcher name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportContext {
    /// The name the panel starts with and Reset restores.
    pub default_name: String,
    /// Launcher icon path, empty when the profile has none.
    pub icon_path: String,
    /// Read-only `(label, value)` facts (Classic metadata rows).
    pub facts: Vec<(String, String)>,
    /// Whether every input export needs is set (Classic `canExport`).
    pub can_export: bool,
    /// Launcher files on disk for this name.
    pub status: LauncherStatus,
}

/// Launcher files on disk for the open name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LauncherStatus {
    /// File-name slug.
    pub slug: String,
    /// The script exists.
    pub script_exists: bool,
    /// The desktop entry exists.
    pub desktop_entry_exists: bool,
    /// The files no longer match the profile.
    pub is_stale: bool,
}

/// Classic status chip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    /// Files exist but are out of date.
    Stale,
    /// Both files exist and match.
    Exported,
    /// Neither file exists.
    NotExported,
    /// Only one file exists.
    Partial,
}

impl LauncherStatus {
    /// Classic's status for these files.
    pub fn kind(&self) -> StatusKind {
        match (self.is_stale, self.script_exists, self.desktop_entry_exists) {
            (true, _, _) => StatusKind::Stale,
            (false, true, true) => StatusKind::Exported,
            (false, false, false) => StatusKind::NotExported,
            _ => StatusKind::Partial,
        }
    }

    /// Whether any launcher file exists (Classic shows Delete then).
    pub fn any_file(&self) -> bool {
        self.script_exists || self.desktop_entry_exists
    }
}

impl StatusKind {
    /// Chip label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Stale => "Stale",
            Self::Exported => "Exported",
            Self::NotExported => "Not Exported",
            Self::Partial => "Partial",
        }
    }

    /// The sentence next to the chip.
    pub fn message(self) -> &'static str {
        match self {
            Self::Stale => "Launcher files are out of date with the current profile.",
            Self::Exported => "Launcher files are exported and up to date.",
            Self::NotExported => "No launcher files are currently exported.",
            Self::Partial => "Only one launcher file exists for this profile.",
        }
    }
}

/// A finished export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exported {
    /// Launcher title with the automatic suffix.
    pub display_name: String,
    /// File-name slug.
    pub slug: String,
    /// The script's home-redacted path.
    pub script: String,
    /// The desktop entry's home-redacted path.
    pub desktop_entry: String,
}

/// What a delete did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deleted {
    /// At least one file was removed.
    pub deleted_any: bool,
    /// Files kept because CrossHook did not write them.
    pub kept: usize,
}

/// The two generated files shown in the preview and the executable script body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// Dialog title: the launcher name with the automatic suffix.
    pub display_name: String,
    /// Slug, for the suggested file names.
    pub slug: String,
    /// The launcher script (with placement header).
    pub script: String,
    /// The launcher script to write to disk, starting with the shebang.
    pub script_body: String,
    /// The desktop entry (with placement header).
    pub desktop_entry: String,
}

/// Which preview file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewFile {
    /// The launcher script.
    Script,
    /// The desktop entry.
    DesktopEntry,
}

impl PreviewFile {
    /// Name used in labels and notices.
    pub fn noun(self) -> &'static str {
        match self {
            Self::Script => "Script",
            Self::DesktopEntry => "Desktop entry",
        }
    }

    /// The suggested file name for `slug` (the exported names).
    pub fn suggested_name(self, slug: &str) -> String {
        match self {
            Self::Script => format!("{slug}-trainer.sh"),
            Self::DesktopEntry => format!("crosshook-{slug}-trainer.desktop"),
        }
    }

    /// The file extension.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Script => "sh",
            Self::DesktopEntry => "desktop",
        }
    }
}

/// A finished action to announce (a toast).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// Toast title.
    pub title: String,
    /// Toast body.
    pub body: Option<String>,
    /// Whether it reports a failure.
    pub failed: bool,
    /// Bumps per notice so the screen shows each once.
    pub seq: u64,
}
