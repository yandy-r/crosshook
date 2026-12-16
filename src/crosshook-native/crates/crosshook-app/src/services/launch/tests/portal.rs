//! GameMode portal registration happens only after a successful spawn
//! (YAN-1530): a start that fails earlier must not leave GameMode engaged.

use std::io;
use std::sync::{Arc, Mutex};

use crosshook_core::launch::LaunchRequest;

use super::super::portal::{PortalRegistrar, RegistrationFuture};
use super::helpers::{FakeSpawner, Harness, Metadata};

/// Records, for every registration, how many commands had been spawned.
struct RecordingPortal {
    spawner: Arc<FakeSpawner>,
    spawned_at_registration: Mutex<Vec<usize>>,
}

impl RecordingPortal {
    fn new(spawner: Arc<FakeSpawner>) -> Arc<Self> {
        Arc::new(Self {
            spawner,
            spawned_at_registration: Mutex::new(Vec::new()),
        })
    }

    fn registrations(&self) -> Vec<usize> {
        self.spawned_at_registration.lock().unwrap().clone()
    }
}

impl PortalRegistrar for RecordingPortal {
    fn register<'a>(
        &'a self,
        _request: &'a LaunchRequest,
        _effective_method: &'static str,
    ) -> RegistrationFuture<'a> {
        let spawned = self.spawner.captured().len();
        self.spawned_at_registration.lock().unwrap().push(spawned);
        Box::pin(async { None })
    }
}

fn harness_with_portal() -> (Harness, Arc<RecordingPortal>) {
    let mut harness = Harness::new(Metadata::Enabled);
    let portal = RecordingPortal::new(harness.spawner.clone());
    harness.service = harness.service.clone().with_portal(portal.clone());
    (harness, portal)
}

#[tokio::test]
async fn a_failed_spawn_never_registers_the_portal() {
    let (harness, portal) = harness_with_portal();
    for trainer in [false, true] {
        let request = harness.proton_request("portal-spawn-failure");
        harness
            .spawner
            .fail_next(io::Error::other("scripted spawn failure"));
        let started = if trainer {
            harness.service.start_trainer(request).await
        } else {
            harness.service.start_game(request).await
        };
        assert!(started.is_err(), "spawn fails");
    }
    assert!(
        portal.registrations().is_empty(),
        "no registration may outlive a failed start"
    );
}

#[tokio::test]
async fn a_successful_start_registers_the_portal_once_after_spawn() {
    let (harness, portal) = harness_with_portal();
    for trainer in [false, true] {
        let request = harness.proton_request("portal-started");
        let before = harness.spawner.captured().len();
        let session = if trainer {
            harness.service.start_trainer(request).await
        } else {
            harness.service.start_game(request).await
        }
        .expect("start succeeds");
        let registrations = portal.registrations();
        assert_eq!(
            registrations.last(),
            Some(&(before + 1)),
            "registered once the child was spawned"
        );
        Harness::collect(session).await;
    }
    assert_eq!(portal.registrations().len(), 2);
}
