//! Profile lifecycle calls for the profile workspace (YAN-887): list,
//! rename, duplicate, delete and the launcher check before a delete.
//!
//! Every mutation goes through `crosshook_app::services::profiles::ProfileWriter`
//! (the same calls the Classic `profile_rename`, `profile_duplicate` and
//! `profile_delete` commands make), so on-disk and metadata results match
//! Classic: rename moves favorites, collections, launch history and the
//! last-used setting and removes launchers exported under the old name;
//! duplicate picks `"<name> (Copy)"`; delete cleans up exported launchers
//! first, best effort.

use crosshook_core::profile::ProfileStore;
use crosshook_view_model::ServiceError;

use super::call::LocalFuture;
use super::Session;

/// Shown under the rename field for a name the store refuses.
pub const INVALID_NAME: &str =
    "Profile names cannot contain / \\ : < > \" | ? * or control characters, or be . or ..";

/// `name` trimmed when the profile store accepts it as a file name. Pure: no
/// I/O, so views may call it per keystroke.
pub fn validate_profile_name(name: &str) -> Result<String, String> {
    ProfileStore::validate_profile_name(name).map_err(|_| INVALID_NAME.to_owned())
}

/// The profile calls the workspace makes. Every future resolves off the
/// foreground thread's critical path.
pub trait ProfileActionsPort: 'static {
    /// Saved profile names, sorted.
    fn list(&self) -> LocalFuture<Result<Vec<String>, ServiceError>>;
    /// Renames `old` to `new`; `true` when an exported launcher was removed.
    fn rename(&self, old: String, new: String) -> LocalFuture<Result<bool, ServiceError>>;
    /// Duplicates `name`; the copy's name.
    fn duplicate(&self, name: String) -> LocalFuture<Result<String, ServiceError>>;
    /// Deletes `name` and its exported launchers.
    fn delete(&self, name: String) -> LocalFuture<Result<(), ServiceError>>;
    /// Whether `name` has exported launcher files.
    fn has_launcher(&self, name: String) -> LocalFuture<Result<bool, ServiceError>>;
}

/// The production port over `crosshook-app`.
#[derive(Clone)]
pub struct AppProfileActions {
    session: Session,
}

impl AppProfileActions {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            session: session.clone(),
        }
    }

    /// A port over a test fixture's app.
    #[cfg(feature = "test-support")]
    pub fn for_fixture(fixture: &super::fixture::FixtureApp) -> Self {
        Self::new(&super::fixture::fixture_session(fixture))
    }

    fn run<T: Send + 'static>(
        &self,
        work: impl std::future::Future<Output = Result<T, crosshook_app::AppError>> + Send + 'static,
    ) -> LocalFuture<Result<T, ServiceError>> {
        let spawned = self.session.run(work);
        Box::pin(async move { Ok(spawned.await??) })
    }
}

impl ProfileActionsPort for AppProfileActions {
    fn list(&self) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        let app = self.session.app().clone();
        self.run(async move {
            let mut names = app.services().profiles.list().await?;
            names.sort();
            Ok(names)
        })
    }

    fn rename(&self, old: String, new: String) -> LocalFuture<Result<bool, ServiceError>> {
        let app = self.session.app().clone();
        let last_used_profile = self.session.last_used_profile().clone();
        self.run(async move {
            // Record queued selections while the old profile name still exists.
            // ProfileWriter then moves the setting only if it names that profile.
            last_used_profile.flush().await;
            let commit = app.services().profiles.rename(old, new).await?;
            Ok(commit.into_output())
        })
    }

    fn duplicate(&self, name: String) -> LocalFuture<Result<String, ServiceError>> {
        let app = self.session.app().clone();
        self.run(async move {
            let commit = app.services().profiles.duplicate(name).await?;
            Ok(commit.into_output().name)
        })
    }

    fn delete(&self, name: String) -> LocalFuture<Result<(), ServiceError>> {
        let app = self.session.app().clone();
        self.run(async move {
            app.services().profiles.delete(name).await?;
            Ok(())
        })
    }

    fn has_launcher(&self, name: String) -> LocalFuture<Result<bool, ServiceError>> {
        let app = self.session.app().clone();
        self.run(async move {
            let info = app
                .services()
                .launcher_export
                .check_for_profile(name)
                .await?;
            Ok(info.script_exists || info.desktop_entry_exists)
        })
    }
}

#[cfg(test)]
mod tests;
