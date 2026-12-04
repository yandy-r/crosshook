use std::future::Future;

use crosshook_core::game_images::{
    cached_game_image, download_and_cache_image, import_custom_art, GameImageType,
};
use crosshook_core::metadata::MetadataStore;
use crosshook_core::settings::SettingsStore;
use crosshook_core::steam_metadata::{lookup_steam_metadata, SteamMetadataLookupResult};
use tokio_util::sync::CancellationToken;

use super::SteamService;
use crate::services::run_blocking;
use crate::{AppError, AppErrorKind};

impl SteamService {
    /// Looks up Steam details, retaining core's fresh/stale/unavailable states.
    #[tracing::instrument(skip_all)]
    pub async fn fetch_game_metadata(
        &self,
        app_id: String,
        force_refresh: Option<bool>,
    ) -> Result<SteamMetadataLookupResult, AppError> {
        let store = self.metadata.clone();
        let runtime = tokio::runtime::Handle::current();
        // Core mixes async HTTP with synchronous SQLite. Poll its future on a
        // blocking worker, using the caller's runtime for the HTTP reactor.
        run_blocking(move || {
            Ok(runtime.block_on(lookup_steam_metadata(
                &store,
                &app_id,
                force_refresh.unwrap_or(false),
            )))
        })
        .await
    }

    /// The shared art lookup (library, Hero, Classic): core's cache-first
    /// chain, which may download without a SteamGridDB key through the public
    /// Steam CDN. Offline mode, or settings that cannot be read, makes it
    /// cache-only: a fresh cached file, else a stale one, else `Unavailable`.
    #[tracing::instrument(skip_all)]
    pub async fn fetch_cover_art(
        &self,
        app_id: String,
        image_type: Option<String>,
    ) -> Result<Option<String>, AppError> {
        self.fetch_cover_art_cancellable(app_id, image_type, CancellationToken::new())
            .await
    }

    /// [`Self::fetch_cover_art`] that stops when `cancel` fires: before the
    /// lookup starts nothing is read or downloaded, and during a download
    /// the download is dropped. Either way it returns `Cancelled`. A
    /// download whose bytes are already being written to the cache may
    /// leave that file without its cache row; the next download for the same
    /// art overwrites it.
    #[tracing::instrument(skip_all)]
    pub async fn fetch_cover_art_cancellable(
        &self,
        app_id: String,
        image_type: Option<String>,
        cancel: CancellationToken,
    ) -> Result<Option<String>, AppError> {
        self.fetch_art(app_id, image_type, KeyPolicy::CdnWithoutKey, cancel)
            .await
    }

    /// The profile editor's explicit Fetch. Cache-only when offline, when no
    /// SteamGridDB key is configured, or when settings cannot be read, so a
    /// keyless user is never sent to the network from the editor; online and
    /// keyed, core's cache-first SteamGridDB → Steam CDN → stale chain runs.
    #[tracing::instrument(skip_all)]
    pub async fn fetch_profile_art(
        &self,
        app_id: String,
        image_type: Option<String>,
    ) -> Result<Option<String>, AppError> {
        self.fetch_art(
            app_id,
            image_type,
            KeyPolicy::CacheOnlyWithoutKey,
            CancellationToken::new(),
        )
        .await
    }

    async fn fetch_art(
        &self,
        app_id: String,
        image_type: Option<String>,
        policy: KeyPolicy,
        cancel: CancellationToken,
    ) -> Result<Option<String>, AppError> {
        let image_type = parse_image_type(image_type.as_deref(), false)?;
        fetch_art_with(
            self.metadata.clone(),
            self.settings.clone(),
            app_id,
            image_type,
            policy,
            cancel,
            |store, app_id, image_type, api_key| async move {
                download_and_cache_image(&store, &app_id, image_type, api_key.as_deref()).await
            },
        )
        .await
    }

    /// Imports cover, portrait or background art with core's format validation.
    #[tracing::instrument(skip_all)]
    pub async fn import_custom_art(
        &self,
        source_path: String,
        art_type: Option<String>,
    ) -> Result<String, AppError> {
        let image_type = parse_image_type(art_type.as_deref(), true)?;
        run_blocking(move || {
            import_custom_art(&source_path, image_type)
                .map_err(|message| AppError::new(AppErrorKind::Io, message))
        })
        .await
    }
}

pub(super) fn parse_image_type(
    value: Option<&str>,
    custom: bool,
) -> Result<GameImageType, AppError> {
    match value.unwrap_or("cover") {
        "cover" => Ok(GameImageType::Cover),
        "hero" if !custom => Ok(GameImageType::Hero),
        "capsule" if !custom => Ok(GameImageType::Capsule),
        "portrait" => Ok(GameImageType::Portrait),
        "background" => Ok(GameImageType::Background),
        other => Err(AppError::validation(
            if custom { "art_type" } else { "image_type" },
            format!(
                "Unknown {} type: {other}",
                if custom { "art" } else { "image" }
            ),
        )),
    }
}

/// Whether a fetch may download without a SteamGridDB key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KeyPolicy {
    /// The shared library lookup: keyless, core still tries the public Steam
    /// CDN (the long-standing keyless chain).
    CdnWithoutKey,
    /// The profile editor's explicit fetch: keyless is cache-only.
    CacheOnlyWithoutKey,
}

/// How an art fetch may reach game art.
#[derive(PartialEq, Eq)]
pub(super) enum ArtAccess {
    /// Offline mode, no key where one is required, or settings that could not
    /// be read: only the local cache is consulted and nothing is downloaded.
    CacheOnly,
    /// Art may be downloaded, authenticated with the key when one is present.
    Online(Option<String>),
}

impl std::fmt::Debug for ArtAccess {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CacheOnly => formatter.write_str("CacheOnly"),
            Self::Online(Some(_)) => formatter.write_str("Online(Some(<redacted>))"),
            Self::Online(None) => formatter.write_str("Online(None)"),
        }
    }
}

impl ArtAccess {
    /// Reads the current settings under `policy`. The key only ever lives in
    /// the [`Self::Online`] value: it is never a tracing field or error
    /// message. Offline mode is cache-only for every policy. Unreadable or
    /// malformed settings fail closed: the offline state is unknown, so the
    /// lookup stays cache-only rather than being allowed onto the network.
    pub(super) fn from_settings(settings: &SettingsStore, policy: KeyPolicy) -> Self {
        let settings = match settings.load() {
            Ok(settings) => settings,
            Err(error) => {
                tracing::debug!(
                    summary = %error.redacted_summary(),
                    "settings unreadable; game art is cache-only"
                );
                return Self::CacheOnly;
            }
        };
        if settings.offline_mode {
            return Self::CacheOnly;
        }
        match settings
            .steamgriddb_api_key
            .filter(|key| !key.trim().is_empty())
        {
            Some(key) => Self::Online(Some(key)),
            None => match policy {
                KeyPolicy::CdnWithoutKey => Self::Online(None),
                KeyPolicy::CacheOnlyWithoutKey => Self::CacheOnly,
            },
        }
    }
}

/// Maps core's `Result<Option<String>, String>` onto the service contract:
/// `None` is `Unavailable` and a hard failure is `Io`.
fn art_result(result: Result<Option<String>, String>) -> Result<Option<String>, AppError> {
    match result {
        Ok(Some(path)) => Ok(Some(path)),
        // Core has already attempted its stale-cache fallback before None.
        Ok(None) => Err(AppError::new(
            AppErrorKind::Unavailable,
            "game image is unavailable",
        )),
        Err(message) => Err(AppError::new(AppErrorKind::Io, message)),
    }
}

// The injected download lets offline and key-handling tests remain deterministic
// without changing URLs, environment variables or the public service contract.
// It is invoked only when settings allow the network and `cancel` has not
// fired; once `cancel` fires the download future is dropped at its next await.
pub(super) async fn fetch_art_with<F, Fut>(
    store: MetadataStore,
    settings: SettingsStore,
    app_id: String,
    image_type: GameImageType,
    policy: KeyPolicy,
    cancel: CancellationToken,
    fetch: F,
) -> Result<Option<String>, AppError>
where
    F: FnOnce(MetadataStore, String, GameImageType, Option<String>) -> Fut + Send + 'static,
    Fut: Future<Output = Result<Option<String>, String>>,
{
    let runtime = tokio::runtime::Handle::current();
    run_blocking(move || {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let api_key = match ArtAccess::from_settings(&settings, policy) {
            // Offline, keyless where a key is required, or unreadable settings:
            // the cache only, so `fetch` is never invoked.
            ArtAccess::CacheOnly => {
                return art_result(cached_game_image(&store, &app_id, image_type))
            }
            ArtAccess::Online(api_key) => api_key,
        };
        runtime.block_on(async move {
            // Biased towards the download: a result that is ready in the same
            // poll as the cancellation wins, so its cache write is reported.
            tokio::select! {
                biased;
                result = fetch(store, app_id, image_type, api_key) => art_result(result),
                () = cancel.cancelled() => Err(cancelled()),
            }
        })
    })
    .await
}

fn cancelled() -> AppError {
    AppError::new(AppErrorKind::Cancelled, "game image lookup was cancelled")
}
