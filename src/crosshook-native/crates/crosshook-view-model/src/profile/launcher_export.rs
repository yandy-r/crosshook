//! Launcher export for the open profile (Classic `LauncherExport` and
//! `LauncherPreviewModal`): the launcher name, the read-only facts, the
//! export status (Exported / Partial / Not Exported / Stale), Export,
//! Preview (copy and save each file), Reset and Delete behind a confirm.
//!
//! The service builds every request from the saved profile and the typed
//! launcher name, so effects carry only those two. Answers name the
//! profile and launcher name they were computed for; an answer for an
//! older name or another profile is dropped.
//!
//! State is runtime-only; the launcher files are the only data.

use std::path::PathBuf;

use crate::error::{ServiceError, ServiceErrorKind};
use crate::ViewModel;

mod types;

pub use types::{
    Deleted, ExportContext, Exported, LauncherStatus, Notice, Preview, PreviewFile, StatusKind,
};

/// What runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Busy {
    /// Exporting.
    Exporting,
    /// Generating the preview.
    Previewing,
    /// Deleting.
    Deleting,
    /// The save dialog is open or the file is being written.
    Saving(PreviewFile),
}

/// User actions and service answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherExportIntent {
    /// The panel opened for saved profile `profile`.
    Open(String),
    /// The context for `profile` and `name` (`None`: the default name).
    Loaded {
        /// The load's id ([`LauncherExportEffect::Load`]); only the latest
        /// load's answer counts.
        load: u64,
        /// Launcher name asked for.
        name: Option<String>,
        /// `Ok(None)`: the profile's method has no launcher export.
        result: Result<Option<ExportContext>, ServiceError>,
    },
    /// The launcher name was edited.
    NameChanged(String),
    /// Export (also the stale callout's Re-export).
    Export,
    /// The export ended.
    Exported(Result<Exported, ServiceError>),
    /// Preview.
    Preview,
    /// The preview is ready.
    Previewed(Result<Preview, ServiceError>),
    /// Closes the preview.
    ClosePreview,
    /// Restores the default name and clears the feedback.
    Reset,
    /// Asks to delete the launcher files.
    RequestDelete,
    /// The confirm answered.
    AnswerDelete(bool),
    /// The delete ended.
    Deleted(Result<Deleted, ServiceError>),
    /// Copies a preview file to the clipboard.
    Copy(PreviewFile),
    /// Saves a preview file: opens the save dialog.
    Save(PreviewFile),
    /// The save dialog answered: the file and whether replacing it was
    /// authorized, or `None` when cancelled.
    SaveChosen(Option<(PathBuf, bool)>),
    /// The preview file was written to the (normalized) path.
    Saved(Result<PathBuf, ServiceError>),
}

/// Work the service or the screen does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherExportEffect {
    /// Loads the context for `profile` and `name` (`None`: the default).
    Load {
        /// Id echoed by the answer.
        load: u64,
        /// Saved profile.
        profile: String,
        /// Launcher name.
        name: Option<String>,
    },
    /// Validates and exports.
    Export {
        /// Saved profile.
        profile: String,
        /// Launcher name.
        name: String,
    },
    /// Generates both previews.
    Preview {
        /// Saved profile.
        profile: String,
        /// Launcher name.
        name: String,
    },
    /// Deletes the profile's launcher files.
    /// Deletes the launcher the dialog shows (its slug), never one the
    /// saved profile's own name would point at.
    Delete {
        /// File-name slug of the shown launcher.
        slug: String,
    },
    /// Puts `text` on the clipboard.
    Copy {
        /// Which file.
        file: PreviewFile,
        /// Its text.
        text: String,
    },
    /// Opens the portal save dialog.
    ChooseSave {
        /// Which file.
        file: PreviewFile,
        /// Proposed file name.
        suggested_name: String,
    },
    /// Writes `contents` to `path`.
    WriteFile {
        /// Which file.
        file: PreviewFile,
        /// Destination from the dialog.
        path: PathBuf,
        /// The text.
        contents: String,
        /// Replacing an existing file was authorized.
        replace: bool,
    },
}

/// The panel's state.
#[derive(Debug, Clone, Default)]
pub struct LauncherExportModel {
    profile: Option<String>,
    loading: bool,
    unsupported: bool,
    context: Option<ExportContext>,
    name: String,
    busy: Option<Busy>,
    message: Option<String>,
    error: Option<String>,
    result: Option<Exported>,
    preview: Option<Preview>,
    confirm_seq: Option<u64>,
    notice: Option<Notice>,
    seq: u64,
    /// The latest load's id.
    loads: u64,
}

impl LauncherExportModel {
    /// Nothing open.
    pub fn new() -> Self {
        Self::default()
    }

    /// The open profile.
    pub fn profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    /// Whether the first context load runs.
    pub fn is_loading(&self) -> bool {
        self.loading && self.context.is_none()
    }

    #[cfg(any(test, feature = "testing"))]
    /// Whether a status load for the current name runs (actions wait).
    pub fn is_checking(&self) -> bool {
        self.loading
    }

    /// Whether the profile's launch method has no launcher export.
    pub fn unsupported(&self) -> bool {
        self.unsupported
    }

    /// The context for the current name.
    pub fn context(&self) -> Option<&ExportContext> {
        self.context.as_ref()
    }

    /// The launcher name field.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What runs.
    pub fn busy(&self) -> Option<Busy> {
        self.busy
    }

    /// The last success message.
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// The last error.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The last export.
    pub fn result(&self) -> Option<&Exported> {
        self.result.as_ref()
    }

    /// The open preview.
    pub fn preview(&self) -> Option<&Preview> {
        self.preview.as_ref()
    }

    /// The delete awaiting confirmation (by seq).
    pub fn confirm(&self) -> Option<u64> {
        self.confirm_seq
    }

    /// The last notice.
    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }

    /// Whether Export and Preview may run (Classic `canExport`).
    pub fn can_export(&self) -> bool {
        // The context must describe the name in the field: nothing runs
        // while that name's status is still loading.
        !self.loading
            && self.busy.is_none()
            && self.confirm_seq.is_none()
            && !self.name.trim().is_empty()
            && self.context.as_ref().is_some_and(|c| c.can_export)
    }

    /// Whether Delete is offered (a launcher file exists).
    pub fn can_delete(&self) -> bool {
        !self.loading && self.context.as_ref().is_some_and(|c| c.status.any_file())
    }

    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    fn notify(&mut self, title: impl Into<String>, body: Option<String>, failed: bool) {
        let seq = self.next_seq();
        self.notice = Some(Notice {
            title: title.into(),
            body,
            failed,
            seq,
        });
    }

    fn load(&mut self) -> Vec<LauncherExportEffect> {
        let Some(profile) = self.profile.clone() else {
            return Vec::new();
        };
        self.loading = true;
        self.loads += 1;
        vec![LauncherExportEffect::Load {
            load: self.loads,
            profile,
            name: Some(self.name.clone()),
        }]
    }

    fn clear_feedback(&mut self) {
        self.message = None;
        self.error = None;
        self.result = None;
    }

    fn preview_text(&self, file: PreviewFile) -> Option<String> {
        self.preview.as_ref().map(|p| match file {
            PreviewFile::Script => p.script.clone(),
            PreviewFile::DesktopEntry => p.desktop_entry.clone(),
        })
    }
}

fn kept_sentence(kept: usize) -> String {
    if kept == 1 {
        "1 file was kept because CrossHook did not write it.".to_owned()
    } else {
        format!("{kept} files were kept because CrossHook did not write them.")
    }
}

impl ViewModel for LauncherExportModel {
    type Intent = LauncherExportIntent;
    type Effect = LauncherExportEffect;

    #[allow(clippy::too_many_lines)] // One arm per intent.
    fn reduce(&mut self, intent: LauncherExportIntent) -> Vec<LauncherExportEffect> {
        use LauncherExportEffect as E;
        use LauncherExportIntent as I;
        match intent {
            I::Open(profile) => {
                // The dialog cannot close while an action runs, so nothing
                // is in flight here; ids keep counting so older answers
                // never match.
                let (seq, loads) = (self.seq, self.loads + 1);
                *self = Self {
                    profile: Some(profile.clone()),
                    loading: true,
                    seq,
                    loads,
                    ..Self::default()
                };
                vec![E::Load {
                    load: loads,
                    profile,
                    name: None,
                }]
            }
            I::Loaded { load, name, result } => {
                // Only the latest load's answer counts.
                if load != self.loads {
                    return Vec::new();
                }
                self.loading = false;
                match result {
                    Ok(Some(context)) => {
                        // The first answer fills an untouched field; a name
                        // typed meanwhile stays (its own answer follows).
                        if name.is_none() && self.name.is_empty() {
                            self.name = context.default_name.clone();
                        }
                        self.unsupported = false;
                        self.context = Some(context);
                    }
                    Ok(None) => {
                        self.unsupported = true;
                        self.context = None;
                    }
                    Err(error) if error.kind == ServiceErrorKind::Cancelled => {}
                    Err(error) => {
                        // Classic drops the status: nothing shown may
                        // describe another name.
                        self.context = None;
                        self.error = Some(format!(
                            "Failed to check launcher status: {}",
                            error.message
                        ));
                    }
                }
                Vec::new()
            }
            I::NameChanged(name) => {
                if name == self.name || self.profile.is_none() {
                    return Vec::new();
                }
                self.name = name;
                self.load()
            }
            I::Export => {
                if !self.can_export() {
                    return Vec::new();
                }
                let Some(profile) = self.profile.clone() else {
                    return Vec::new();
                };
                self.busy = Some(Busy::Exporting);
                self.clear_feedback();
                vec![E::Export {
                    profile,
                    name: self.name.clone(),
                }]
            }
            I::Exported(result) => {
                if self.busy != Some(Busy::Exporting) {
                    return Vec::new();
                }
                self.busy = None;
                match result {
                    Ok(exported) => {
                        self.message = Some("Launcher export completed.".to_owned());
                        self.notify(format!("Exported {}", exported.display_name), None, false);
                        self.result = Some(exported);
                    }
                    Err(error) => self.error = Some(error.message),
                }
                self.load()
            }
            I::Preview => {
                if !self.can_export() {
                    return Vec::new();
                }
                let Some(profile) = self.profile.clone() else {
                    return Vec::new();
                };
                self.busy = Some(Busy::Previewing);
                self.error = None;
                vec![E::Preview {
                    profile,
                    name: self.name.clone(),
                }]
            }
            I::Previewed(result) => {
                if self.busy != Some(Busy::Previewing) {
                    return Vec::new();
                }
                self.busy = None;
                match result {
                    Ok(preview) => self.preview = Some(preview),
                    Err(error) => self.error = Some(error.message),
                }
                Vec::new()
            }
            I::ClosePreview => {
                if !matches!(self.busy, Some(Busy::Saving(_))) {
                    self.preview = None;
                }
                Vec::new()
            }
            I::Reset => {
                if self.busy.is_some() {
                    return Vec::new();
                }
                self.clear_feedback();
                let Some(default) = self.context.as_ref().map(|c| c.default_name.clone()) else {
                    return Vec::new();
                };
                if default == self.name {
                    return Vec::new();
                }
                self.name = default;
                self.load()
            }
            I::RequestDelete => {
                if self.busy.is_none() && self.confirm_seq.is_none() && self.can_delete() {
                    self.confirm_seq = Some(self.next_seq());
                }
                Vec::new()
            }
            I::AnswerDelete(confirmed) => {
                if self.confirm_seq.take().is_none() || !confirmed || !self.can_delete() {
                    return Vec::new();
                }
                let Some(slug) = self
                    .context
                    .as_ref()
                    .map(|c| c.status.slug.clone())
                    .filter(|slug| !slug.is_empty())
                else {
                    return Vec::new();
                };
                self.busy = Some(Busy::Deleting);
                self.message = None;
                self.error = None;
                vec![E::Delete { slug }]
            }
            I::Deleted(result) => {
                if self.busy != Some(Busy::Deleting) {
                    return Vec::new();
                }
                self.busy = None;
                match result {
                    Ok(Deleted {
                        deleted_any: true,
                        kept: 0,
                    }) => {
                        self.message = Some("Launcher deleted.".to_owned());
                        self.notify("Launcher deleted", None, false);
                    }
                    Ok(Deleted {
                        deleted_any: true,
                        kept,
                    }) => {
                        self.message = Some(format!("Launcher deleted. {}", kept_sentence(kept)));
                        self.notify("Launcher deleted", Some(kept_sentence(kept)), false);
                    }
                    Ok(Deleted {
                        deleted_any: false,
                        kept,
                    }) if kept > 0 => {
                        self.error =
                            Some(format!("Launcher was not deleted. {}", kept_sentence(kept)));
                    }
                    Ok(Deleted { .. }) => {
                        self.message = Some("Launcher files were already absent.".to_owned());
                    }
                    Err(error) => self.error = Some(error.message),
                }
                self.load()
            }
            I::Copy(file) => match self.preview_text(file) {
                Some(text) => vec![E::Copy { file, text }],
                None => Vec::new(),
            },
            I::Save(file) => {
                if self.busy.is_some() {
                    return Vec::new();
                }
                let Some(preview) = &self.preview else {
                    return Vec::new();
                };
                let suggested_name = file.suggested_name(&preview.slug);
                self.busy = Some(Busy::Saving(file));
                vec![E::ChooseSave {
                    file,
                    suggested_name,
                }]
            }
            I::SaveChosen(choice) => {
                let Some(Busy::Saving(file)) = self.busy else {
                    return Vec::new();
                };
                let (Some((path, replace)), Some(preview)) = (choice, &self.preview) else {
                    self.busy = None;
                    return Vec::new();
                };
                let contents = match file {
                    PreviewFile::Script => preview.script_body.clone(),
                    PreviewFile::DesktopEntry => preview.desktop_entry.clone(),
                };
                vec![E::WriteFile {
                    file,
                    path,
                    contents,
                    replace,
                }]
            }
            I::Saved(result) => {
                let Some(Busy::Saving(file)) = self.busy else {
                    return Vec::new();
                };
                self.busy = None;
                match result {
                    Ok(path) => {
                        let name = path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        self.notify(
                            format!("{} saved", file.noun()),
                            Some(format!("Saved as {name}.")),
                            false,
                        );
                    }
                    Err(error) => {
                        self.notify(
                            format!("Could not save the {}", file.noun().to_lowercase()),
                            Some(error.message),
                            true,
                        );
                    }
                }
                Vec::new()
            }
        }
    }
}

#[cfg(test)]
mod tests;
