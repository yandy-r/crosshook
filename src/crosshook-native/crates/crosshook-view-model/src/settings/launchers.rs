//! Manage Launchers (Classic `ManageLaunchersSection`): the exported
//! launchers on disk with their stale flags, re-export of a stale launcher,
//! delete behind a confirm dialog, and the bulk forms of both.
//!
//! Stale flags come from the service exactly as Classic gets them
//! (`list_launchers`): a launcher whose owning profile changed is stale; a
//! launcher no profile owns (an orphan) is listed without a flag, and has
//! no Re-export (Classic offers it only on stale rows).
//!
//! State is runtime-only; the launcher files are the only data.

use crate::error::{ServiceError, ServiceErrorKind};
use crate::ViewModel;

/// One exported launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LauncherRow {
    /// File-name slug (`<slug>-trainer.sh`); the service's key.
    pub slug: String,
    /// `Name=` of the desktop entry, or the slug.
    pub display_name: String,
    /// The script's home-redacted path, when it exists.
    pub script: Option<String>,
    /// The desktop entry's home-redacted path, when it exists.
    pub desktop_entry: Option<String>,
    /// The owning profile changed since the export.
    pub is_stale: bool,
}

/// What a batch did. Every slug ends in `done` or `failed`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BatchReport {
    /// Slugs the operation finished.
    pub done: Vec<String>,
    /// Slugs it could not finish, with the sanitized reason.
    pub failed: Vec<(String, ServiceError)>,
    /// Files a delete kept because CrossHook did not write them.
    pub kept_files: usize,
}

/// A running operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    /// Re-exporting from the owning profiles.
    Reexport,
    /// Deleting launcher files.
    Delete,
}

/// The delete the user must confirm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteConfirm {
    /// `(slug, display name)` of every launcher to delete.
    pub targets: Vec<(String, String)>,
    /// Bumps per request, so the screen opens each dialog once.
    pub seq: u64,
}

/// A finished operation to announce (the screen shows it as a toast).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// Toast title.
    pub title: String,
    /// Toast body.
    pub body: Option<String>,
    /// Whether anything failed.
    pub failed: bool,
    /// Bumps per notice, so the screen shows each once.
    pub seq: u64,
}

/// User actions and service answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchersIntent {
    /// The section opened: read the list even if a prior visit already loaded it.
    Open,
    /// Lists again (Refresh).
    Refresh,
    /// The listing ended.
    Listed(Result<Vec<LauncherRow>, ServiceError>),
    /// Re-exports one stale launcher.
    Reexport(String),
    /// Re-exports every stale launcher.
    ReexportStale,
    /// Asks to delete one launcher.
    RequestDelete(String),
    /// Asks to delete every listed launcher.
    RequestDeleteAll,
    /// The confirm dialog answered.
    AnswerDelete(bool),
    /// A batch ended.
    Finished(BatchReport),
}

/// Work the service does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchersEffect {
    /// Lists the launchers on disk with their stale flags.
    List,
    /// Re-exports `slugs` from their owning profiles, one after another.
    Reexport(Vec<String>),
    /// Deletes the files of `slugs`, one after another.
    Delete(Vec<String>),
}

/// Where the listing stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListPhase {
    /// Not listed yet.
    #[default]
    NotLoaded,
    /// A listing runs.
    Loading,
    /// Listed at least once.
    Ready,
}

/// The Manage Launchers section's state.
#[derive(Debug, Clone, Default)]
pub struct LaunchersModel {
    rows: Vec<LauncherRow>,
    phase: ListPhase,
    /// Re-entry during a read requires one newer result before mutations can resume.
    refresh_after_listing: bool,
    /// The last batch's failure; stays until the next batch.
    batch_error: Option<String>,
    /// The last listing's failure; cleared by the next good listing.
    list_error: Option<String>,
    busy: Option<(OpKind, Vec<String>)>,
    confirm: Option<DeleteConfirm>,
    notice: Option<Notice>,
    seq: u64,
}

impl LaunchersModel {
    /// Nothing listed yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The launchers on disk (last listing).
    pub fn rows(&self) -> &[LauncherRow] {
        &self.rows
    }

    /// The listing phase.
    pub fn phase(&self) -> ListPhase {
        self.phase
    }

    /// Whether a listing runs.
    pub fn is_listing(&self) -> bool {
        self.phase == ListPhase::Loading
    }

    /// The last error, already sanitized: a batch failure first, then a
    /// listing failure.
    pub fn error(&self) -> Option<&str> {
        self.batch_error.as_deref().or(self.list_error.as_deref())
    }

    /// The running operation and its slugs.
    pub fn busy(&self) -> Option<(OpKind, &[String])> {
        self.busy
            .as_ref()
            .map(|(kind, slugs)| (*kind, slugs.as_slice()))
    }

    /// What runs on `slug`, if anything.
    pub fn busy_on(&self, slug: &str) -> Option<OpKind> {
        self.busy
            .as_ref()
            .filter(|(_, slugs)| slugs.iter().any(|s| s == slug))
            .map(|(kind, _)| *kind)
    }

    /// The delete awaiting confirmation.
    pub fn confirm(&self) -> Option<&DeleteConfirm> {
        self.confirm.as_ref()
    }

    /// The last finished operation.
    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }

    /// How many listed launchers are stale.
    pub fn stale_count(&self) -> usize {
        self.rows.iter().filter(|row| row.is_stale).count()
    }

    /// Whether a batch or delete request may start: nothing runs, no
    /// dialog is open and no listing is in flight (a listing taken before a
    /// change must not land after it).
    pub fn idle(&self) -> bool {
        self.busy.is_none() && self.confirm.is_none() && self.phase != ListPhase::Loading
    }

    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    fn start(&mut self, kind: OpKind, slugs: Vec<String>) -> Vec<LaunchersEffect> {
        if slugs.is_empty() {
            return Vec::new();
        }
        self.batch_error = None;
        self.busy = Some((kind, slugs.clone()));
        vec![match kind {
            OpKind::Reexport => LaunchersEffect::Reexport(slugs),
            OpKind::Delete => LaunchersEffect::Delete(slugs),
        }]
    }

    fn request_delete(&mut self, slugs: Vec<String>) {
        let targets: Vec<(String, String)> = slugs
            .into_iter()
            .filter_map(|slug| {
                self.rows
                    .iter()
                    .find(|row| row.slug == slug)
                    .map(|row| (slug, row.display_name.clone()))
            })
            .collect();
        if targets.is_empty() {
            return;
        }
        let seq = self.next_seq();
        self.confirm = Some(DeleteConfirm { targets, seq });
    }

    fn finish(&mut self, report: BatchReport) -> Vec<LaunchersEffect> {
        let Some((kind, _)) = self.busy.take() else {
            return Vec::new();
        };
        let done = report.done.len();
        let failed = report.failed.len();
        self.batch_error = report.failed.first().map(|(slug, error)| {
            let more = if failed > 1 {
                format!(" ({} more failed.)", failed - 1)
            } else {
                String::new()
            };
            format!("{slug}: {}{more}", error.message)
        });
        let seq = self.next_seq();
        self.notice = Some(notice(kind, done, failed, report.kept_files, seq));
        // Classic lists again after every change.
        self.phase = ListPhase::Loading;
        vec![LaunchersEffect::List]
    }
}

fn plural(count: usize, one: &str, many: &str) -> String {
    if count == 1 {
        format!("{count} {one}")
    } else {
        format!("{count} {many}")
    }
}

fn notice(kind: OpKind, done: usize, failed: usize, kept: usize, seq: u64) -> Notice {
    let (verb, failed_title) = match kind {
        OpKind::Reexport => ("re-exported", "Could not re-export"),
        OpKind::Delete => ("deleted", "Could not delete"),
    };
    let title = if done == 0 && failed > 0 {
        format!("{failed_title} {}", plural(failed, "launcher", "launchers"))
    } else {
        format!("{} {verb}", plural(done, "launcher", "launchers"))
    };
    let mut body = Vec::new();
    if done > 0 && failed > 0 {
        body.push(format!(
            "{} failed.",
            plural(failed, "launcher", "launchers")
        ));
    }
    if kept > 0 {
        body.push(format!(
            "{} kept because CrossHook did not write {}.",
            plural(kept, "file was", "files were"),
            if kept == 1 { "it" } else { "them" }
        ));
    }
    Notice {
        title,
        body: (!body.is_empty()).then(|| body.join(" ")),
        failed: failed > 0,
        seq,
    }
}

impl ViewModel for LaunchersModel {
    type Intent = LaunchersIntent;
    type Effect = LaunchersEffect;

    fn reduce(&mut self, intent: LaunchersIntent) -> Vec<LaunchersEffect> {
        match intent {
            LaunchersIntent::Open if self.is_listing() => {
                self.refresh_after_listing = true;
                Vec::new()
            }
            LaunchersIntent::Open | LaunchersIntent::Refresh => {
                if self.is_listing() || self.busy.is_some() {
                    return Vec::new();
                }
                self.phase = ListPhase::Loading;
                vec![LaunchersEffect::List]
            }
            LaunchersIntent::Listed(result) => {
                if self.phase != ListPhase::Loading {
                    return Vec::new();
                }
                if std::mem::take(&mut self.refresh_after_listing) {
                    return vec![LaunchersEffect::List];
                }
                self.phase = ListPhase::Ready;
                match result {
                    Ok(rows) => {
                        self.rows = rows;
                        self.list_error = None;
                    }
                    Err(error) if error.kind == ServiceErrorKind::Cancelled => {}
                    Err(error) => self.list_error = Some(error.message),
                }
                Vec::new()
            }
            LaunchersIntent::Reexport(slug) => {
                let stale = self.rows.iter().any(|row| row.slug == slug && row.is_stale);
                if !self.idle() || !stale {
                    return Vec::new();
                }
                self.start(OpKind::Reexport, vec![slug])
            }
            LaunchersIntent::ReexportStale => {
                if !self.idle() {
                    return Vec::new();
                }
                let slugs = self
                    .rows
                    .iter()
                    .filter(|row| row.is_stale)
                    .map(|row| row.slug.clone())
                    .collect();
                self.start(OpKind::Reexport, slugs)
            }
            LaunchersIntent::RequestDelete(slug) => {
                if self.idle() {
                    self.request_delete(vec![slug]);
                }
                Vec::new()
            }
            LaunchersIntent::RequestDeleteAll => {
                if self.idle() {
                    let slugs = self.rows.iter().map(|row| row.slug.clone()).collect();
                    self.request_delete(slugs);
                }
                Vec::new()
            }
            LaunchersIntent::AnswerDelete(confirmed) => {
                let Some(confirm) = self.confirm.take() else {
                    return Vec::new();
                };
                if !confirmed {
                    return Vec::new();
                }
                let slugs = confirm.targets.into_iter().map(|(slug, _)| slug).collect();
                self.start(OpKind::Delete, slugs)
            }
            LaunchersIntent::Finished(report) => self.finish(report),
        }
    }
}

#[cfg(test)]
mod tests;
