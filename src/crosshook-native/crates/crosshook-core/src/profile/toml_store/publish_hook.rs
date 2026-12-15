//! Test-only hook that runs inside [`ProfileStore::save_new`](super::ProfileStore::save_new)
//! after the caller's existence check and before the profile file is published, so tests can
//! create a competing file in that window.

use std::cell::RefCell;
use std::path::Path;

type Hook = Box<dyn FnOnce(&Path)>;

thread_local! {
    static HOOK: RefCell<Option<Hook>> = RefCell::new(None);
}

/// Runs `hook` once, with the target path, on this thread's next `save_new` publication.
pub(crate) fn before_next_publish(hook: impl FnOnce(&Path) + 'static) {
    HOOK.with(|slot| *slot.borrow_mut() = Some(Box::new(hook)));
}

pub(super) fn run(path: &Path) {
    if let Some(hook) = HOOK.with(|slot| slot.borrow_mut().take()) {
        hook(path);
    }
}
