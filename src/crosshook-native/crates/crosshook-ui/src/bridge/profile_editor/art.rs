//! Art dependencies carried by the profile editor's existing effect runner,
//! and the host facts its trainer gamescope panel reads (the cached host
//! capabilities and the portal links). Keeping them here preserves
//! `ProfileEditorView::new`'s call shape for every host while allowing tests
//! to omit or replace the production adapters.

use std::rc::Rc;

use crosshook_view_model::launch::options::CapabilityStatus;
use crosshook_view_model::ServiceError;

use super::super::call::LocalFuture;
use super::super::effects::EffectRunner;
use super::super::{AppCoverArt, Session};
use super::ProfileEditorModel;
use crate::media::CoverSource;
use crate::platform::links::ExternalLinks;
use crate::theme::backdrop::BackdropCache;

/// The art adapters a profile editor view needs. All fields are runtime-only.
#[derive(Clone)]
pub struct ProfileEditorArtHost {
    /// Bounded file/remote art loader shared with the media and backdrop views.
    pub covers: Rc<dyn CoverSource>,
    /// Off-thread, hash-and-size keyed pre-blur cache.
    pub backdrop: BackdropCache,
}

impl ProfileEditorArtHost {
    /// A host over injected adapters (principally simulator tests).
    pub fn new(covers: Rc<dyn CoverSource>, backdrop: BackdropCache) -> Self {
        Self { covers, backdrop }
    }

    /// Production adapters over the desktop session. File picking uses the
    /// runner's shared `PortalFileChooser`, not a second chooser adapter.
    pub fn production(session: &Session) -> Self {
        Self {
            covers: Rc::new(AppCoverArt::new(session.clone())),
            backdrop: BackdropCache::new(session.handle().clone()),
        }
    }
}

/// The editor's runner plus its optional art host and host facts. The
/// default test runners have no art host, no capabilities and no links;
/// production gets them from `AppProfileEditor`.
pub trait ProfileEditorRuntime: EffectRunner<ProfileEditorModel> {
    /// Clones the cheap art handles, or returns `None` for a path-only fixture.
    fn art_host(&self) -> Option<ProfileEditorArtHost>;

    /// The host capabilities from the cached readiness snapshot (the trainer
    /// gamescope panel's gate, Classic `useCapabilityGate`). None by default,
    /// so every capability reads unavailable.
    fn capabilities(&self) -> LocalFuture<Result<Vec<CapabilityStatus>, ServiceError>> {
        no_capabilities()
    }

    /// The portal links "Open docs" goes through; `None` hides the action.
    fn external_links(&self) -> Option<Rc<dyn ExternalLinks>> {
        None
    }
}

/// An answer with no capabilities (a port without a backend).
pub(in crate::bridge) fn no_capabilities(
) -> LocalFuture<Result<Vec<CapabilityStatus>, ServiceError>> {
    Box::pin(std::future::ready(Ok(Vec::new())))
}
