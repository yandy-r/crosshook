//! Cover-art loading for [`crate::media::CoverArt`]: the production
//! [`CoverSource`].
//!
//! One load: the Steam/art service resolves the app id to a cached file
//! (`SteamService::fetch_cover_art`, which owns the on-disk cache, the
//! download and its URL and format checks; there is no second fetch path),
//! then a blocking worker reads at most [`MAX_ENCODED_BYTES`] and decodes with
//! [`decode_cover`]. Everything runs on the app runtime; the foreground
//! thread only awaits the result.
//!
//! At most [`MAX_CONCURRENT_RESOLVES`] lookups (which may download) and
//! [`MAX_CONCURRENT_DECODES`] reads and decodes run at once, in separate
//! pools so a slow download never holds up covers already on disk, and a
//! fast scroll cannot fill the blocking pool or stack decode buffers.
//! Dropping a load's future cancels it: a queued load then never starts a
//! step it has not reached, and a download under way is dropped
//! (`SteamService::fetch_cover_art_cancellable`). A read or decode already
//! under way runs to completion and its result is discarded.

use std::io::Read as _;
use std::path::Path;
use std::sync::Arc;

use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::AppErrorKind;
use crosshook_view_model::profile::editor::ArtKind;
use crosshook_view_model::ServiceErrorKind;

use super::call::LocalFuture;
use super::runtime;
use super::Session;
use crate::media::{
    decode_cover, ColourCache, Cover, CoverFailure, CoverKey, CoverSource, TextureSize,
    MAX_ENCODED_BYTES,
};

/// Art lookups (cache hit or download) running at the same time.
pub const MAX_CONCURRENT_RESOLVES: usize = 4;
/// File reads plus decodes running at the same time.
pub const MAX_CONCURRENT_DECODES: usize = 2;

/// Loads cover art through `crosshook-app`.
pub struct AppCoverArt {
    session: Session,
    colours: Arc<ColourCache>,
    resolves: Arc<Semaphore>,
    decodes: Arc<Semaphore>,
}

impl AppCoverArt {
    /// A loader over the bootstrapped app, with an empty colour cache.
    pub fn new(session: Session) -> Self {
        Self {
            session,
            colours: Arc::default(),
            resolves: Arc::new(Semaphore::new(MAX_CONCURRENT_RESOLVES)),
            decodes: Arc::new(Semaphore::new(MAX_CONCURRENT_DECODES)),
        }
    }
}

impl CoverSource for AppCoverArt {
    fn load(&self, key: CoverKey) -> LocalFuture<Result<Cover, CoverFailure>> {
        let cancel = CancelOnDrop::default();
        let token = cancel.token();
        let app = self.session.app().clone();
        let colours = self.colours.clone();
        let (resolves, decodes) = (self.resolves.clone(), self.decodes.clone());
        let work = self.session.run(async move {
            let path = match key.custom_path.clone() {
                Some(path) => path,
                None => {
                    let _permit = acquire(&resolves, &token).await?;
                    resolve(&app, key.app_id.clone(), key.kind, token.clone()).await?
                }
            };
            let _permit = acquire(&decodes, &token).await?;
            tokio::task::spawn_blocking(move || {
                load_file(Path::new(&path), key.size, &token, &colours)
            })
            .await
            .unwrap_or_else(|_| Err(CoverFailure::Read("decode worker panicked".into())))
        });
        Box::pin(async move {
            // Held until the load finishes; dropped early, it cancels.
            let _cancel = cancel;
            match work.await {
                Ok(result) => result,
                Err(error) if error.kind == ServiceErrorKind::Cancelled => {
                    Err(CoverFailure::Cancelled)
                }
                Err(_) => Err(CoverFailure::Fetch("cover art task failed".into())),
            }
        })
    }
}

/// A permit from `pool`, or `Cancelled` when the load was dropped while it
/// queued. The pools are never closed.
async fn acquire(
    pool: &Arc<Semaphore>,
    cancelled: &CancellationToken,
) -> Result<tokio::sync::OwnedSemaphorePermit, CoverFailure> {
    let permit = pool
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| CoverFailure::Cancelled)?;
    if cancelled.is_cancelled() {
        return Err(CoverFailure::Cancelled);
    }
    Ok(permit)
}

/// The cached art file for `app_id`, downloaded first when needed; a
/// download still running when `cancel` fires is dropped.
async fn resolve(
    app: &BootstrappedApp,
    app_id: String,
    kind: ArtKind,
    cancel: CancellationToken,
) -> Result<String, CoverFailure> {
    match app
        .services()
        .steam
        .fetch_cover_art_cancellable(app_id, Some(kind.as_str().to_owned()), cancel)
        .await
    {
        Ok(Some(path)) => Ok(path),
        Ok(None) => Err(CoverFailure::Unavailable),
        Err(error) if error.kind() == AppErrorKind::Unavailable => Err(CoverFailure::Unavailable),
        Err(error) if error.kind() == AppErrorKind::Cancelled => Err(CoverFailure::Cancelled),
        // Core's messages can name cache paths; log only the kind.
        Err(error) => Err(CoverFailure::Fetch(format!("{:?}", error.kind()))),
    }
}

/// Reads and decodes `path` on a blocking worker, unless `cancelled` is set
/// before either step.
fn load_file(
    path: &Path,
    size: TextureSize,
    cancelled: &CancellationToken,
    colours: &ColourCache,
) -> Result<Cover, CoverFailure> {
    runtime::assert_off_ui_thread();
    if cancelled.is_cancelled() {
        return Err(CoverFailure::Cancelled);
    }
    let bytes = read_bounded(path, MAX_ENCODED_BYTES)?;
    if cancelled.is_cancelled() {
        return Err(CoverFailure::Cancelled);
    }
    decode_cover(&bytes, size, colours)
        .map_err(|(hash, error)| CoverFailure::Decode { hash, error })
}

/// The bytes of the regular file at `path`, refusing anything over `limit`
/// without reading past it. A symlink, FIFO or device is refused before it
/// is opened (opening a FIFO would block the worker). Errors carry no path.
#[allow(clippy::disallowed_methods)] // runs on a blocking worker, never the UI thread
fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, CoverFailure> {
    let read_error = |error: std::io::Error| CoverFailure::Read(error.kind().to_string());
    let not_regular = || CoverFailure::Read("not a regular file".into());
    if !std::fs::symlink_metadata(path)
        .map_err(read_error)?
        .file_type()
        .is_file()
    {
        return Err(not_regular());
    }
    let file = std::fs::File::open(path).map_err(read_error)?;
    let metadata = file.metadata().map_err(read_error)?;
    if !metadata.is_file() {
        return Err(not_regular());
    }
    let too_large = || CoverFailure::Read(format!("larger than {limit} bytes"));
    if metadata.len() > limit as u64 {
        return Err(too_large());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    // The file may grow after the stat; never read more than limit + 1.
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(read_error)?;
    if bytes.len() > limit {
        return Err(too_large());
    }
    Ok(bytes)
}

/// Cancels its token when dropped: the load's future went away.
#[derive(Default)]
struct CancelOnDrop(CancellationToken);

impl CancelOnDrop {
    fn token(&self) -> CancellationToken {
        self.0.clone()
    }
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

#[cfg(all(test, feature = "test-support"))]
mod fixture_tests;
#[cfg(test)]
mod tests;
