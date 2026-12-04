//! The fake collections port the collection tests drive: an in-memory store
//! with knobs to hold or fail calls.

use std::cell::RefCell;
use std::future::ready;
use std::path::PathBuf;
use std::rc::Rc;

use crosshook_view_model::library::collection_defaults::{
    DefaultsEdit, EffectiveLaunch, LaunchDefaults,
};
use crosshook_view_model::library::collection_import::ImportReview;
use crosshook_view_model::library::collections::{CollectionRow, CollectionSummary};
use crosshook_view_model::ServiceError;

use crosshook_view_model::file_dialog::SaveMode;

use crate::bridge::{CollectionsPort, LocalFuture};
use crate::platform::dialogs::FileDialogs;

/// What the fake collections store holds and saw.
#[derive(Default)]
pub(super) struct Store {
    pub(super) all: Vec<CollectionSummary>,
    /// `(collection id, profile)` memberships.
    pub(super) members: Vec<(String, String)>,
    pub(super) reads: usize,
    pub(super) writes: Vec<(String, String, bool)>,
    pub(super) created: Vec<String>,
    /// While true, `create` waits for `create_release`.
    pub(super) hold_create: bool,
    pub(super) create_release: Option<tokio::sync::oneshot::Sender<String>>,
    /// How many `set_description` calls fail before one succeeds.
    pub(super) fail_descriptions: usize,
    /// Every `set_description` call, in order.
    pub(super) descriptions: Vec<(String, Option<String>)>,
    /// While true, `list` answers only when its sender in `held_lists` fires.
    pub(super) hold_lists: bool,
    pub(super) held_lists: Vec<tokio::sync::oneshot::Sender<()>>,
    /// While true, `members` answers only when its sender in `held_members` fires.
    pub(super) hold_members: bool,
    pub(super) held_members: Vec<tokio::sync::oneshot::Sender<()>>,
    /// How many `members` reads fail before one succeeds.
    pub(super) fail_members: usize,
    /// Stored launch defaults by collection id.
    pub(super) defaults: Vec<(String, LaunchDefaults)>,
    /// Every `save_defaults` call, in order.
    pub(super) saved_defaults: Vec<(String, DefaultsEdit)>,
    /// What `effective` answers, and every `(collection, profile)` it was asked for.
    pub(super) effective: EffectiveLaunch,
    pub(super) effective_reads: Vec<(String, String)>,
    /// While true, `defaults` / `save_defaults` answer only when their senders fire.
    pub(super) hold_defaults: bool,
    pub(super) held_defaults: Vec<tokio::sync::oneshot::Sender<()>>,
    pub(super) hold_saves: bool,
    pub(super) held_saves: Vec<tokio::sync::oneshot::Sender<()>>,
    pub(super) hold_effective: bool,
    pub(super) held_effective: Vec<tokio::sync::oneshot::Sender<()>>,
    /// The chooser export and import open; `None` hides them.
    pub(super) dialogs: Option<Rc<dyn FileDialogs>>,
    /// Every `export` call, and whether exports fail.
    pub(super) exports: Vec<(String, PathBuf, SaveMode)>,
    pub(super) fail_export: bool,
    /// What `preview_import` answers, and every path it was asked to read.
    pub(super) import_review: Option<ImportReview>,
    pub(super) previews: Vec<PathBuf>,
    /// While true, `preview_import` answers only when its sender in `held_previews` fires.
    pub(super) hold_previews: bool,
    pub(super) held_previews: Vec<tokio::sync::oneshot::Sender<()>>,
    /// Every `apply_import` call; an error message makes it fail.
    pub(super) applied: Vec<(String, Option<String>, Vec<Option<String>>)>,
    pub(super) fail_apply: Option<String>,
    pub(super) discarded: usize,
}

#[derive(Clone, Default)]
pub(in crate::screens::library::tests) struct FakeCollections(pub(super) Rc<RefCell<Store>>);

impl FakeCollections {
    pub(super) fn release_create(&self, id: String) {
        if let Some(sender) = self.0.borrow_mut().create_release.take() {
            let _ = sender.send(id);
        }
    }
}

impl CollectionsPort for FakeCollections {
    fn available(&self) -> bool {
        true
    }

    fn assignment(
        &self,
        profile: String,
    ) -> LocalFuture<Result<(Vec<CollectionSummary>, Vec<String>), ServiceError>> {
        let mut store = self.0.borrow_mut();
        store.reads += 1;
        let member_of = store
            .members
            .iter()
            .filter(|(_, name)| *name == profile)
            .map(|(id, _)| id.clone())
            .collect();
        Box::pin(ready(Ok((store.all.clone(), member_of))))
    }

    fn set_member(
        &self,
        collection_id: String,
        profile: String,
        member: bool,
    ) -> LocalFuture<Result<(), ServiceError>> {
        let mut store = self.0.borrow_mut();
        store
            .writes
            .push((collection_id.clone(), profile.clone(), member));
        let entry = (collection_id, profile);
        store.members.retain(|existing| *existing != entry);
        if member {
            store.members.push(entry);
        }
        Box::pin(ready(Ok(())))
    }

    fn create(&self, name: String) -> LocalFuture<Result<String, ServiceError>> {
        let mut store = self.0.borrow_mut();
        if store.hold_create {
            let (sender, receiver) = tokio::sync::oneshot::channel();
            store.create_release = Some(sender);
            let held = self.0.clone();
            return Box::pin(async move {
                let id = receiver.await.unwrap_or_else(|_| "held".to_owned());
                let mut store = held.borrow_mut();
                store.created.push(name.clone());
                store.all.push(CollectionSummary {
                    id: id.clone(),
                    name,
                });
                Ok(id)
            });
        }
        let id = format!("new-{}", store.created.len());
        store.created.push(name.clone());
        store.all.push(CollectionSummary {
            id: id.clone(),
            name,
        });
        Box::pin(ready(Ok(id)))
    }

    fn list(&self) -> LocalFuture<Result<Vec<CollectionRow>, ServiceError>> {
        let mut store = self.0.borrow_mut();
        // Snapshot now, so a held read answers with what the store held when it began.
        let rows: Vec<CollectionRow> = store
            .all
            .iter()
            .map(|row| CollectionRow {
                id: row.id.clone(),
                name: row.name.clone(),
                description: None,
                profile_count: store.members.iter().filter(|(id, _)| id == &row.id).count(),
            })
            .collect();
        if store.hold_lists {
            let (sender, receiver) = tokio::sync::oneshot::channel();
            store.held_lists.push(sender);
            return Box::pin(async move {
                let _ = receiver.await;
                Ok(rows)
            });
        }
        Box::pin(ready(Ok(rows)))
    }

    fn rename(&self, collection_id: String, name: String) -> LocalFuture<Result<(), ServiceError>> {
        let mut store = self.0.borrow_mut();
        if let Some(row) = store.all.iter_mut().find(|row| row.id == collection_id) {
            row.name = name;
        }
        Box::pin(ready(Ok(())))
    }

    fn delete(&self, collection_id: String) -> LocalFuture<Result<(), ServiceError>> {
        let mut store = self.0.borrow_mut();
        store.all.retain(|row| row.id != collection_id);
        store.members.retain(|(id, _)| id != &collection_id);
        Box::pin(ready(Ok(())))
    }

    fn set_description(
        &self,
        collection_id: String,
        description: Option<String>,
    ) -> LocalFuture<Result<(), ServiceError>> {
        let mut store = self.0.borrow_mut();
        store.descriptions.push((collection_id, description));
        if store.fail_descriptions > 0 {
            store.fail_descriptions -= 1;
            return Box::pin(ready(Err(ServiceError::new(
                crosshook_view_model::ServiceErrorKind::Unavailable,
                "description write failed",
            ))));
        }
        Box::pin(ready(Ok(())))
    }

    fn members(&self, collection_id: String) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        let mut store = self.0.borrow_mut();
        if store.fail_members > 0 {
            store.fail_members -= 1;
            return Box::pin(ready(Err(ServiceError::new(
                crosshook_view_model::ServiceErrorKind::Unavailable,
                "members read failed",
            ))));
        }
        // Snapshot now, so a held read answers with what the store held when it began.
        let names: Vec<String> = store
            .members
            .iter()
            .filter(|(id, _)| id == &collection_id)
            .map(|(_, name)| name.clone())
            .collect();
        if store.hold_members {
            let (sender, receiver) = tokio::sync::oneshot::channel();
            store.held_members.push(sender);
            return Box::pin(async move {
                let _ = receiver.await;
                Ok(names)
            });
        }
        Box::pin(ready(Ok(names)))
    }

    fn defaults(&self, collection_id: String) -> LocalFuture<Result<LaunchDefaults, ServiceError>> {
        let store = self.0.borrow();
        // Snapshot now, so a held read answers with what the store held when it began.
        let found = store
            .defaults
            .iter()
            .find(|(id, _)| *id == collection_id)
            .map(|(_, defaults)| defaults.clone())
            .unwrap_or_default();
        if store.hold_defaults {
            drop(store);
            let (sender, receiver) = tokio::sync::oneshot::channel();
            self.0.borrow_mut().held_defaults.push(sender);
            return Box::pin(async move {
                let _ = receiver.await;
                Ok(found)
            });
        }
        Box::pin(ready(Ok(found)))
    }

    fn save_defaults(
        &self,
        collection_id: String,
        edit: DefaultsEdit,
    ) -> LocalFuture<Result<(), ServiceError>> {
        let mut store = self.0.borrow_mut();
        store
            .saved_defaults
            .push((collection_id.clone(), edit.clone()));
        let other = store
            .defaults
            .iter()
            .find(|(id, _)| *id == collection_id)
            .map(|(_, defaults)| defaults.other_overrides.clone())
            .unwrap_or_default();
        store.defaults.retain(|(id, _)| *id != collection_id);
        store.defaults.push((
            collection_id,
            LaunchDefaults {
                method: edit.method,
                network_isolation: edit.network_isolation,
                env: edit.env,
                other_overrides: other,
            },
        ));
        if store.hold_saves {
            let (sender, receiver) = tokio::sync::oneshot::channel();
            store.held_saves.push(sender);
            return Box::pin(async move {
                let _ = receiver.await;
                Ok(())
            });
        }
        Box::pin(ready(Ok(())))
    }

    fn effective(
        &self,
        collection_id: String,
        profile: String,
    ) -> LocalFuture<Result<EffectiveLaunch, ServiceError>> {
        let mut store = self.0.borrow_mut();
        store.effective_reads.push((collection_id, profile));
        let answer = store.effective.clone();
        if store.hold_effective {
            let (sender, receiver) = tokio::sync::oneshot::channel();
            store.held_effective.push(sender);
            return Box::pin(async move {
                let _ = receiver.await;
                Ok(answer)
            });
        }
        Box::pin(ready(Ok(answer)))
    }

    fn dialogs(&self) -> Option<Rc<dyn FileDialogs>> {
        self.0.borrow().dialogs.clone()
    }

    fn export(
        &self,
        collection_id: String,
        path: PathBuf,
        mode: SaveMode,
    ) -> LocalFuture<Result<PathBuf, ServiceError>> {
        let mut store = self.0.borrow_mut();
        store.exports.push((collection_id, path.clone(), mode));
        if store.fail_export {
            return Box::pin(ready(Err(ServiceError::new(
                crosshook_view_model::ServiceErrorKind::Conflict,
                "a file already exists there",
            ))));
        }
        Box::pin(ready(Ok(path)))
    }

    fn preview_import(&self, path: PathBuf) -> LocalFuture<Result<ImportReview, ServiceError>> {
        let mut store = self.0.borrow_mut();
        store.previews.push(path);
        let answer = store.import_review.clone().ok_or_else(|| {
            ServiceError::new(
                crosshook_view_model::ServiceErrorKind::Validation {
                    field: "collection_preset",
                },
                "unsupported schema version",
            )
        });
        if store.hold_previews {
            let (sender, receiver) = tokio::sync::oneshot::channel();
            store.held_previews.push(sender);
            return Box::pin(async move {
                let _ = receiver.await;
                answer
            });
        }
        Box::pin(ready(answer))
    }

    fn apply_import(
        &self,
        name: String,
        description: Option<String>,
        resolutions: Vec<Option<String>>,
    ) -> LocalFuture<Result<String, ServiceError>> {
        let mut store = self.0.borrow_mut();
        store.applied.push((name.clone(), description, resolutions));
        if let Some(message) = store.fail_apply.clone() {
            return Box::pin(ready(Err(ServiceError::new(
                crosshook_view_model::ServiceErrorKind::Conflict,
                message,
            ))));
        }
        let id = format!("imported-{}", store.applied.len());
        store.all.push(CollectionSummary {
            id: id.clone(),
            name,
        });
        Box::pin(ready(Ok(id)))
    }

    fn discard_import(&self) {
        self.0.borrow_mut().discarded += 1;
    }
}
