//! Process-lifetime single-instance guard owned by the bootstrapped app.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::{ActivationHandler, ActivationRelay, BusClaim, InstanceLock, InstanceLockState};

/// Holds the lock and the bus name for the whole process and relays
/// activations to the UI.
pub struct InstanceGuard {
    /// Held for its `Drop`: the runtime-dir lock lasts until the process exits.
    #[cfg_attr(
        not(feature = "test-seams"),
        expect(dead_code, reason = "held only so the lock lasts until exit")
    )]
    lock: Option<InstanceLock>,
    bus: Mutex<Option<BusClaim>>,
    relay: Arc<ActivationRelay>,
    unguarded: bool,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl InstanceGuard {
    pub(crate) fn new(
        state: InstanceLockState,
        bus: Option<BusClaim>,
        relay: Arc<ActivationRelay>,
        unguarded: bool,
    ) -> Self {
        let lock = match state {
            InstanceLockState::Held(lock) => Some(lock),
            InstanceLockState::Unavailable(_) => None,
        };
        Self {
            lock,
            bus: Mutex::new(bus),
            relay,
            unguarded,
        }
    }

    /// Whether this process holds the runtime-dir lock. It stays held until
    /// the process exits.
    #[cfg(feature = "test-seams")]
    #[doc(hidden)]
    pub fn holds_lock(&self) -> bool {
        self.lock.is_some()
    }

    /// Whether this process owns the `dev.crosshook.CrossHook` bus name.
    #[cfg(feature = "test-seams")]
    #[doc(hidden)]
    pub fn owns_bus_name(&self) -> bool {
        locked(&self.bus).is_some()
    }

    /// Whether nothing guards this process (`degraded.instance_unguarded`).
    pub fn is_unguarded(&self) -> bool {
        self.unguarded
    }

    /// Installs the UI's window-raising handler and delivers the latest
    /// activation that arrived before it existed.
    pub fn set_activation_handler(&self, handler: impl ActivationHandler) {
        self.relay.set_handler(Arc::new(handler));
    }

    /// Gives up the bus name (idempotent). Shells call it when they start
    /// exiting, so a relaunch during shutdown is told the instance is going
    /// away instead of activating a window that no longer exists.
    pub async fn release_bus_name(&self) {
        let claim = locked(&self.bus).take();
        if let Some(claim) = claim {
            claim.release().await;
        }
    }
}

impl Drop for InstanceGuard {
    /// Startup failed (or the process is tearing down): callers waiting for
    /// the UI are answered "shutting down" instead of "activated".
    fn drop(&mut self) {
        self.relay.close();
    }
}

static_assertions::assert_impl_all!(InstanceGuard: Send, Sync);
