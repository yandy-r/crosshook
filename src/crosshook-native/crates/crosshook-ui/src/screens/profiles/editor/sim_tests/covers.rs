//! The scripted cover source of the editor simulator tests: solid,
//! deterministic covers (gold for a custom file, blue for automatic art)
//! that answer at once, or wait for the test's release while held, as a slow
//! decoder would.

use std::cell::{Cell, RefCell};
use std::future::ready;
use std::sync::Arc;

use gpui::RenderImage;
use image::{Frame, Rgba, RgbaImage};
use tokio::sync::oneshot;

use super::support::{AUTO, CUSTOM};
use crate::bridge::LocalFuture;
use crate::media::{ContentHash, Cover, CoverFailure, CoverKey, CoverSource};

#[derive(Default)]
pub(super) struct ScriptedCovers {
    loads: RefCell<Vec<CoverKey>>,
    hold: Cell<bool>,
    pending: RefCell<Vec<(CoverKey, oneshot::Sender<Result<Cover, CoverFailure>>)>>,
}

/// A solid cover for `key`, so a rebuilt backdrop is observable by its size.
fn solid_cover(key: &CoverKey) -> Cover {
    let c = if key.custom_path.is_some() {
        CUSTOM
    } else {
        AUTO
    };
    let (w, h) = (key.size.width(), key.size.height());
    // gpui textures are BGRA, as the decoder writes them.
    let image = RenderImage::new([Frame::new(RgbaImage::from_pixel(
        w,
        h,
        Rgba([c.b, c.g, c.r, 255]),
    ))]);
    Cover {
        image: Arc::new(image),
        colour: Some(c),
        hash: ContentHash::of(format!("{key:?}").as_bytes()),
        bytes: key.size.bytes(),
    }
}

impl CoverSource for ScriptedCovers {
    fn load(&self, key: CoverKey) -> LocalFuture<Result<Cover, CoverFailure>> {
        self.loads.borrow_mut().push(key.clone());
        if !self.hold.get() {
            return Box::pin(ready(Ok(solid_cover(&key))));
        }
        let (reply, answer) = oneshot::channel();
        self.pending.borrow_mut().push((key, reply));
        Box::pin(async move { answer.await.unwrap_or(Err(CoverFailure::Cancelled)) })
    }
}

impl ScriptedCovers {
    /// Every load requested so far, in order.
    pub(super) fn loads(&self) -> Vec<CoverKey> {
        self.loads.borrow().clone()
    }

    /// Forgets the log, so a phase counts only its own loads.
    pub(super) fn reset(&self) {
        self.loads.borrow_mut().clear();
    }

    /// Holds every later load until released.
    pub(super) fn hold(&self, hold: bool) {
        self.hold.set(hold);
    }

    /// The loads waiting for a release, oldest first.
    pub(super) fn pending(&self) -> Vec<CoverKey> {
        self.pending
            .borrow()
            .iter()
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// Answers every held load with its cover.
    pub(super) fn release(&self) {
        for (key, reply) in self.pending.borrow_mut().drain(..) {
            let _ = reply.send(Ok(solid_cover(&key)));
        }
    }

    /// Answers every held load as missing art.
    pub(super) fn release_missing(&self) {
        for (_, reply) in self.pending.borrow_mut().drain(..) {
            let _ = reply.send(Err(CoverFailure::Unavailable));
        }
    }
}

/// Sorted identities of `keys`, for multiset comparisons.
pub(super) fn keyed(keys: &[CoverKey]) -> Vec<String> {
    let mut keys: Vec<_> = keys.iter().map(|key| format!("{key:?}")).collect();
    keys.sort();
    keys
}
