//! Art dependencies carried by the profile editor's existing effect runner.
//! Keeping them here preserves `ProfileEditorView::new`'s call shape for every
//! host while allowing tests to omit or replace the production adapters.

use std::rc::Rc;

use super::super::effects::EffectRunner;
use super::super::{AppCoverArt, Session};
use super::ProfileEditorModel;
use crate::media::CoverSource;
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

/// The editor's runner plus its optional art host. The default test runners
/// have no art host; production gets one from `AppProfileEditor`.
pub trait ProfileEditorRuntime: EffectRunner<ProfileEditorModel> {
    /// Clones the cheap art handles, or returns `None` for a path-only fixture.
    fn art_host(&self) -> Option<ProfileEditorArtHost>;
}
