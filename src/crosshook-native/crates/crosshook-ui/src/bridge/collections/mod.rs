//! Collection membership for the Library card menu (YAN-2722): the
//! collections, a game's memberships, add / remove and create, through
//! `crosshook_app::services::collections` (the calls Classic's
//! `collection_list`, `collections_for_profile`, `collection_add_profile`,
//! `collection_remove_profile` and `collection_create` commands make).
//!
//! The menu reads the collections and memberships each time it opens, so it
//! keeps no copy that could go stale and needs no change event.

use crosshook_view_model::library::collection_defaults::{
    DefaultsEdit, EffectiveLaunch, LaunchDefaults,
};
use crosshook_view_model::library::collection_import::ImportReview;
use crosshook_view_model::library::collections::{CollectionRow, CollectionSummary};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use crosshook_view_model::file_dialog::SaveMode;
use crosshook_view_model::ServiceError;

use crosshook_app::bootstrap::BootstrappedApp;

use super::call::LocalFuture;
use super::session::run_on;
use super::Session;
use crate::platform::dialogs::FileDialogs;

/// The collection calls the Library makes. Every future resolves off the
/// foreground thread's critical path.
pub trait CollectionsPort: 'static {
    /// Whether collections can be stored (the metadata store is available). A
    /// flag read, no I/O.
    fn available(&self) -> bool;
    /// Every collection, in the store's order, and the ids of those `profile`
    /// belongs to.
    fn assignment(
        &self,
        profile: String,
    ) -> LocalFuture<Result<(Vec<CollectionSummary>, Vec<String>), ServiceError>>;
    /// Adds `profile` to the collection, or removes it when `member` is false.
    fn set_member(
        &self,
        collection_id: String,
        profile: String,
        member: bool,
    ) -> LocalFuture<Result<(), ServiceError>>;
    /// Creates a collection named `name` (trimmed by the store) and returns its id.
    fn create(&self, name: String) -> LocalFuture<Result<String, ServiceError>>;
    /// Every collection with its member count, in the store's order.
    fn list(&self) -> LocalFuture<Result<Vec<CollectionRow>, ServiceError>>;
    /// Renames a collection.
    fn rename(&self, collection_id: String, name: String) -> LocalFuture<Result<(), ServiceError>>;
    /// Deletes a collection; an unknown id succeeds.
    fn delete(&self, collection_id: String) -> LocalFuture<Result<(), ServiceError>>;
    /// Sets or clears a collection's description.
    fn set_description(
        &self,
        collection_id: String,
        description: Option<String>,
    ) -> LocalFuture<Result<(), ServiceError>>;
    /// The member profile names of a collection, in the store's order.
    fn members(&self, collection_id: String) -> LocalFuture<Result<Vec<String>, ServiceError>>;
    /// A collection's stored launch defaults.
    fn defaults(&self, collection_id: String) -> LocalFuture<Result<LaunchDefaults, ServiceError>>;
    /// Saves the defaults editor's fields; the collection's other overrides stay.
    fn save_defaults(
        &self,
        collection_id: String,
        edit: DefaultsEdit,
    ) -> LocalFuture<Result<(), ServiceError>>;
    /// `profile`'s launch settings with the collection's saved defaults merged in, as a
    /// launch from that collection gets them.
    fn effective(
        &self,
        collection_id: String,
        profile: String,
    ) -> LocalFuture<Result<EffectiveLaunch, ServiceError>>;
    /// The file dialogs export and import open (the portal in the app); `None` hides
    /// them.
    fn dialogs(&self) -> Option<Rc<dyn FileDialogs>>;
    /// Writes the collection's preset TOML to the chosen host `path`; `mode` says whether
    /// the chooser authorized replacing an existing file. Returns the path written.
    fn export(
        &self,
        collection_id: String,
        path: PathBuf,
        mode: SaveMode,
    ) -> LocalFuture<Result<PathBuf, ServiceError>>;
    /// Reads the preset file at host `path` and returns what the review shows; nothing is
    /// written. The port keeps this preview for [`Self::apply_import`].
    fn preview_import(&self, path: PathBuf) -> LocalFuture<Result<ImportReview, ServiceError>>;
    /// Creates the collection from the last previewed file with the review's answers and
    /// returns its id; the file is not read again.
    fn apply_import(
        &self,
        name: String,
        description: Option<String>,
        resolutions: Vec<Option<String>>,
    ) -> LocalFuture<Result<String, ServiceError>>;
    /// Forgets the last preview (the review was cancelled).
    fn discard_import(&self);
}

/// The production port over `crosshook-app`.
#[derive(Clone)]
pub struct AppCollections {
    app: BootstrappedApp,
    dialogs: Option<Rc<dyn FileDialogs>>,
    /// The preview the review shows, applied as is.
    pending: Rc<RefCell<Option<crosshook_core::profile::CollectionImportPreview>>>,
}

impl AppCollections {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
            dialogs: Some(super::file_dialogs(session)),
            pending: Rc::default(),
        }
    }

    /// A port over a test fixture's app.
    #[cfg(feature = "test-support")]
    pub fn for_fixture(fixture: &super::fixture::FixtureApp) -> Self {
        Self {
            app: fixture.app().clone(),
            dialogs: None,
            pending: Rc::default(),
        }
    }

    fn run<T: Send + 'static>(
        &self,
        work: impl std::future::Future<Output = Result<T, crosshook_app::AppError>> + Send + 'static,
    ) -> LocalFuture<Result<T, ServiceError>> {
        let spawned = run_on(&self.app, work);
        Box::pin(async move { Ok(spawned.await??) })
    }
}

impl CollectionsPort for AppCollections {
    fn available(&self) -> bool {
        self.app.stores().metadata.is_available()
    }

    fn assignment(
        &self,
        profile: String,
    ) -> LocalFuture<Result<(Vec<CollectionSummary>, Vec<String>), ServiceError>> {
        let service = self.app.services().collections.clone();
        self.run(async move {
            let all = service.list().await?;
            let member_of = service.collections_for_profile(profile).await?;
            Ok((
                all.into_iter()
                    .map(|row| CollectionSummary {
                        id: row.collection_id,
                        name: row.name,
                    })
                    .collect(),
                member_of.into_iter().map(|row| row.collection_id).collect(),
            ))
        })
    }

    fn set_member(
        &self,
        collection_id: String,
        profile: String,
        member: bool,
    ) -> LocalFuture<Result<(), ServiceError>> {
        let service = self.app.services().collections.clone();
        self.run(async move {
            if member {
                service.add_profile(collection_id, profile).await
            } else {
                service.remove_profile(collection_id, profile).await
            }
        })
    }

    fn create(&self, name: String) -> LocalFuture<Result<String, ServiceError>> {
        let service = self.app.services().collections.clone();
        self.run(async move { service.create(name).await })
    }

    fn list(&self) -> LocalFuture<Result<Vec<CollectionRow>, ServiceError>> {
        let service = self.app.services().collections.clone();
        self.run(async move {
            Ok(service
                .list()
                .await?
                .into_iter()
                .map(|row| CollectionRow {
                    id: row.collection_id,
                    name: row.name,
                    description: row.description,
                    profile_count: usize::try_from(row.profile_count.max(0)).unwrap_or(0),
                })
                .collect())
        })
    }

    fn rename(&self, collection_id: String, name: String) -> LocalFuture<Result<(), ServiceError>> {
        let service = self.app.services().collections.clone();
        self.run(async move { service.rename(collection_id, name).await })
    }

    fn delete(&self, collection_id: String) -> LocalFuture<Result<(), ServiceError>> {
        let service = self.app.services().collections.clone();
        self.run(async move { service.delete(collection_id).await })
    }

    fn set_description(
        &self,
        collection_id: String,
        description: Option<String>,
    ) -> LocalFuture<Result<(), ServiceError>> {
        let service = self.app.services().collections.clone();
        self.run(async move { service.update_description(collection_id, description).await })
    }

    fn members(&self, collection_id: String) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        let service = self.app.services().collections.clone();
        self.run(async move { service.list_profiles(collection_id).await })
    }

    fn defaults(&self, collection_id: String) -> LocalFuture<Result<LaunchDefaults, ServiceError>> {
        let service = self.app.services().collections.clone();
        self.run(async move {
            let section = service.get_defaults(collection_id).await?;
            Ok(super::collection_defaults::launch_defaults(section))
        })
    }

    fn save_defaults(
        &self,
        collection_id: String,
        edit: DefaultsEdit,
    ) -> LocalFuture<Result<(), ServiceError>> {
        let service = self.app.services().collections.clone();
        let edit = super::collection_defaults::service_edit(edit);
        self.run(async move { service.update_launch_defaults(collection_id, edit).await })
    }

    fn effective(
        &self,
        collection_id: String,
        profile: String,
    ) -> LocalFuture<Result<EffectiveLaunch, ServiceError>> {
        let app = self.app.clone();
        self.run(async move {
            let merged =
                super::collection_defaults::effective_profile(app, collection_id, profile).await?;
            Ok(super::collection_defaults::effective_launch(&merged))
        })
    }

    fn dialogs(&self) -> Option<Rc<dyn FileDialogs>> {
        self.dialogs.clone()
    }

    fn export(
        &self,
        collection_id: String,
        path: PathBuf,
        mode: SaveMode,
    ) -> LocalFuture<Result<PathBuf, ServiceError>> {
        let service = self.app.services().collections.clone();
        self.run(async move {
            service
                .export_to_file(collection_id, path, mode == SaveMode::Replace)
                .await
        })
    }

    fn preview_import(&self, path: PathBuf) -> LocalFuture<Result<ImportReview, ServiceError>> {
        let service = self.app.services().collections.clone();
        let read = self.run(async move {
            service
                .import_from_toml(path.to_string_lossy().into_owned())
                .await
        });
        let pending = self.pending.clone();
        Box::pin(async move {
            let preview = read.await?;
            let review = super::collection_import::review(&preview);
            *pending.borrow_mut() = Some(preview);
            Ok(review)
        })
    }

    fn apply_import(
        &self,
        name: String,
        description: Option<String>,
        resolutions: Vec<Option<String>>,
    ) -> LocalFuture<Result<String, ServiceError>> {
        let Some(preview) = self.pending.borrow().clone() else {
            return Box::pin(std::future::ready(Err(ServiceError::new(
                crosshook_view_model::ServiceErrorKind::Validation { field: "preview" },
                "There is no reviewed preset to import.",
            ))));
        };
        let service = self.app.services().collections.clone();
        let apply = crosshook_app::services::collections::ImportApply {
            name,
            description,
            resolutions,
        };
        let pending = self.pending.clone();
        let write = self.run(async move { service.apply_import(preview, apply).await });
        Box::pin(async move {
            let id = write.await?;
            pending.borrow_mut().take();
            Ok(id)
        })
    }

    fn discard_import(&self) {
        self.pending.borrow_mut().take();
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
