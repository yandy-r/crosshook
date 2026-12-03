//! Collection membership for the Library card menu (YAN-2722): the
//! collections, a game's memberships, add / remove and create, through
//! `crosshook_app::services::collections` (the calls Classic's
//! `collection_list`, `collections_for_profile`, `collection_add_profile`,
//! `collection_remove_profile` and `collection_create` commands make).
//!
//! The menu reads the collections and memberships each time it opens, so it
//! keeps no copy that could go stale and needs no change event.

use crosshook_view_model::library::collections::{CollectionRow, CollectionSummary};
use crosshook_view_model::ServiceError;

use crosshook_app::bootstrap::BootstrappedApp;

use super::call::LocalFuture;
use super::session::run_on;
use super::Session;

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
}

/// The production port over `crosshook-app`.
#[derive(Clone)]
pub struct AppCollections {
    app: BootstrappedApp,
}

impl AppCollections {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
        }
    }

    /// A port over a test fixture's app.
    #[cfg(feature = "test-support")]
    pub fn for_fixture(fixture: &super::fixture::FixtureApp) -> Self {
        Self {
            app: fixture.app().clone(),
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
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;

    /// Polls a port future while the fixture app's runtime does the work.
    #[allow(clippy::disallowed_methods)] // test driver waits for the app runtime, never a UI thread
    fn wait<T>(future: LocalFuture<T>) -> T {
        use std::task::{Context, Poll, Waker};
        use std::time::{Duration, Instant};
        let mut future = future;
        let mut cx = Context::from_waker(Waker::noop());
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Poll::Ready(value) = std::future::Future::poll(future.as_mut(), &mut cx) {
                return value;
            }
            assert!(Instant::now() < deadline, "port future did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The production port against the real collections service on the fixture stores:
    /// create, add, read back the membership, remove.
    #[test]
    fn the_production_port_creates_and_toggles_memberships() {
        let fixture = super::super::fixture::fixture_app().expect("fixture app");
        let port = AppCollections::for_fixture(&fixture);
        let profile = "bench-game-0000".to_owned();
        assert!(port.available());

        let id = wait(port.create("  RPGs ".to_owned())).expect("create");
        let (all, member_of) = wait(port.assignment(profile.clone())).expect("read");
        assert_eq!(
            all,
            [CollectionSummary {
                id: id.clone(),
                name: "RPGs".into()
            }]
        );
        assert!(member_of.is_empty());

        wait(port.set_member(id.clone(), profile.clone(), true)).expect("add");
        let (_, member_of) = wait(port.assignment(profile.clone())).expect("read");
        assert_eq!(member_of, std::slice::from_ref(&id));

        wait(port.set_member(id, profile.clone(), false)).expect("remove");
        let (_, member_of) = wait(port.assignment(profile)).expect("read");
        assert!(member_of.is_empty());
    }
}
