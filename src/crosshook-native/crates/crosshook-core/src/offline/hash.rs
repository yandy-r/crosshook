use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{TimeZone, Utc};
use uuid::Uuid;

use crate::metadata::offline_store::{lookup_trainer_hash_cache, upsert_trainer_hash_cache};
use crate::metadata::{MetadataStore, MetadataStoreError, TrainerFile, TrainerHashCacheRow};
use crate::platform::{normalize_flatpak_host_path, resolved_host_path_is_file};
use rusqlite::Connection;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HashVerifyResult {
    pub hash: String,
    pub from_cache: bool,
    pub file_size: u64,
    /// `true` when no hash cache was available (metadata database disabled):
    /// the digest was computed from the file and not stored as a baseline.
    /// Additive wire field; older payloads without it read as `false`.
    #[serde(default)]
    pub uncached: bool,
}

/// The SQLite trainer hash cache for one profile. Borrows the store so callers
/// can release the connection and writer transaction while reading the file.
#[derive(Clone, Copy)]
pub struct TrainerHashCache<'a> {
    store: &'a MetadataStore,
    profile_id: &'a str,
}

impl<'a> TrainerHashCache<'a> {
    pub fn new(store: &'a MetadataStore, profile_id: &'a str) -> Self {
        Self { store, profile_id }
    }

    fn lookup(
        &self,
        conn: &Connection,
        path: &TrainerHashPath<'_>,
    ) -> Result<Option<TrainerHashCacheRow>, MetadataStoreError> {
        let normalized = lookup_trainer_hash_cache(conn, self.profile_id, &path.normalized_key())?;
        if !path.has_alias() {
            return Ok(normalized);
        }

        // Older versions could maintain two rows for the same trainer. Use the
        // more recently verified baseline when they disagree, with the normalized
        // row taking precedence on a tie. Both timestamps are written in UTC.
        let legacy = lookup_trainer_hash_cache(conn, self.profile_id, &path.raw.to_string_lossy())?;
        Ok(match (normalized, legacy) {
            (Some(normalized), Some(legacy)) if legacy.verified_at > normalized.verified_at => {
                Some(legacy)
            }
            (normalized, legacy) => normalized.or(legacy),
        })
    }

    fn upsert(
        &self,
        conn: &Connection,
        path: &TrainerHashPath<'_>,
        stamp: &FileStamp,
        hash: &str,
        prior: Option<&TrainerHashCacheRow>,
    ) -> Result<(), MetadataStoreError> {
        let key = path.normalized_key();
        let now = Utc::now().to_rfc3339();
        // A canonical upsert must win over the legacy row even if the clock
        // has gone backwards since the last verification.
        let verified_at = prior.map_or(now.as_str(), |row| row.verified_at.as_str().max(&now));
        let cache_id = prior
            .filter(|row| row.file_path == key)
            .map(|row| row.cache_id.clone())
            .unwrap_or_else(|| Uuid::new_v4().simple().to_string());
        upsert_trainer_hash_cache(
            conn,
            &cache_id,
            self.profile_id,
            &key,
            Some(stamp.size),
            stamp.modified.as_deref(),
            hash,
            verified_at,
            prior.map_or(now.as_str(), |row| row.created_at.as_str()),
            &now,
        )
    }
}

/// Use one resolved path for file I/O and the canonical cache key. Keep the
/// spelling that old releases used as a compatibility key.
pub(super) struct TrainerHashPath<'a> {
    raw: &'a Path,
    effective: Cow<'a, Path>,
}

impl<'a> TrainerHashPath<'a> {
    pub(super) fn resolve(path: &'a Path) -> Self {
        let Some(raw) = path.to_str().map(str::trim) else {
            return Self {
                raw: path,
                effective: Cow::Borrowed(path),
            };
        };
        Self {
            raw: Path::new(raw),
            effective: Cow::Owned(PathBuf::from(normalize_flatpak_host_path(raw))),
        }
    }

    fn has_alias(&self) -> bool {
        self.effective.as_os_str() != self.raw.as_os_str()
    }

    pub(super) fn is_file(&self) -> bool {
        resolved_host_path_is_file(&self.effective) || (self.has_alias() && self.raw.is_file())
    }

    fn open(&self) -> Option<TrainerFile<'_>> {
        // The resolved host path can be outside the Flatpak filesystem grants.
        // In that case a portal path can still supply bytes for the same key.
        TrainerFile::open(&self.effective).or_else(|| {
            if self.has_alias() {
                TrainerFile::open(self.raw)
            } else {
                None
            }
        })
    }

    fn normalized_key(&self) -> Cow<'_, str> {
        self.effective.to_string_lossy()
    }
}

struct FileStamp {
    size: i64,
    modified: Option<String>,
}

impl FileStamp {
    fn new(meta: &std::fs::Metadata) -> Result<Self, MetadataStoreError> {
        let size = i64::try_from(meta.len()).map_err(|_| {
            MetadataStoreError::Validation("trainer file size exceeds i64 range".to_string())
        })?;
        let modified = meta
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
            .and_then(|dur| {
                Utc.timestamp_opt(dur.as_secs() as i64, dur.subsec_nanos())
                    .single()
            })
            .map(|dt| dt.to_rfc3339());
        Ok(Self { size, modified })
    }

    fn matches(&self, row: &TrainerHashCacheRow) -> bool {
        row.file_size == Some(self.size) && row.file_modified_at == self.modified
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BaselineUpdate {
    /// Readiness may create or refresh a baseline with the same content.
    Preserve,
    /// Manual verification accepts the current contents as the baseline.
    Accept,
}

/// Verifies the trainer and accepts its current hash as the baseline. An
/// unchanged file can reuse its cached digest. With no usable cache, return
/// an uncached digest. Missing or unreadable files return `None`.
pub fn verify_trainer_hash(
    cache: Option<TrainerHashCache<'_>>,
    trainer_path: &Path,
) -> Result<Option<HashVerifyResult>, MetadataStoreError> {
    verify_resolved_trainer_hash(
        cache,
        &TrainerHashPath::resolve(trainer_path),
        BaselineUpdate::Accept,
    )
}

pub(super) fn verify_resolved_trainer_hash(
    cache: Option<TrainerHashCache<'_>>,
    path: &TrainerHashPath<'_>,
    baseline_update: BaselineUpdate,
) -> Result<Option<HashVerifyResult>, MetadataStoreError> {
    let Some(file) = path.open() else {
        return Ok(None);
    };
    let file_size = file.stat().len();
    let uncached = |hash| HashVerifyResult {
        hash,
        from_cache: false,
        file_size,
        uncached: true,
    };

    let Some(cache) = cache else {
        return Ok(memoized_digest(file).map(uncached));
    };

    let stamp = FileStamp::new(file.stat())?;
    let prior = match cache
        .store
        .with_sqlite_conn("lookup trainer hash", |conn| cache.lookup(conn, path))
    {
        Ok(prior) => prior,
        Err(error) => {
            tracing::warn!(%error, "trainer hash cache unreadable; hashing uncached");
            return Ok(memoized_digest(file).map(uncached));
        }
    };
    if let Some(row) = prior.as_ref().filter(|row| stamp.matches(row)) {
        return Ok(Some(HashVerifyResult {
            hash: row.sha256_hash.clone(),
            from_cache: true,
            file_size,
            uncached: false,
        }));
    }

    let Some(hash) = file.hash() else {
        return Ok(None);
    };

    let stored = cache
        .store
        .with_sqlite_conn("refresh trainer hash", |conn| {
            let latest = cache.lookup(conn, path)?;
            if latest != prior {
                // A concurrent caller updated the baseline while this file was read.
                return Ok(latest.is_some_and(|row| stamp.matches(&row) && row.sha256_hash == hash));
            }
            if baseline_update == BaselineUpdate::Preserve
                && latest.as_ref().is_some_and(|row| row.sha256_hash != hash)
            {
                // Readiness has checked the file. Keep the accepted baseline so
                // the launch check can report the change until the user accepts it.
                return Ok(true);
            }
            cache.upsert(conn, path, &stamp, &hash, latest.as_ref())?;
            Ok(true)
        });

    if let Err(error) = &stored {
        tracing::warn!(%error, "trainer hash cache not writable; result is uncached");
    }
    Ok(Some(HashVerifyResult {
        hash,
        from_cache: false,
        file_size,
        uncached: !stored.unwrap_or(false),
    }))
}

/// Key of [`memoized_digest`]: the file and the stat fields the SQLite cache
/// also trusts.
type DigestKey = (PathBuf, u64, Option<SystemTime>);

/// Most digests [`memoized_digest`] keeps before it starts over.
const DIGEST_MEMO_CAP: usize = 256;

/// The trainer digest when no hash cache is usable, memoized in process
/// memory (runtime-only) by path, size and mtime, so degraded scans and
/// launch checks do not re-hash unchanged trainers every time.
fn memoized_digest(file: TrainerFile<'_>) -> Option<String> {
    let meta = file.stat();
    static MEMO: OnceLock<Mutex<HashMap<DigestKey, String>>> = OnceLock::new();
    let memo = MEMO.get_or_init(Mutex::default);
    let key = (file.path().to_path_buf(), meta.len(), meta.modified().ok());
    if let Some(hash) = memo.lock().ok().and_then(|m| m.get(&key).cloned()) {
        return Some(hash);
    }
    // Hash outside the lock; a poisoned memo only costs a re-hash.
    let hash = file.hash()?;
    if let Ok(mut memo) = memo.lock() {
        if memo.len() >= DIGEST_MEMO_CAP {
            memo.clear();
        }
        memo.insert(key, hash.clone());
    }
    Some(hash)
}

/// Normalizes a 64-character hex SHA-256 digest (optional `0x` prefix).
pub fn normalize_sha256_hex(input: &str) -> Option<String> {
    let s = input.trim();
    let s = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s)
        .trim();
    if s.len() != 64 || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(s.to_ascii_lowercase())
}

/// Result of comparing the on-disk trainer digest to the cached baseline.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum TrainerHashBaselineResult {
    /// Trainer path missing or not a file.
    #[default]
    SkippedNoTrainerPath,
    /// File exists but could not be hashed.
    Unverifiable,
    /// Cached baseline matches the current file (or metadata was refreshed without content change).
    OkMatched,
    /// No prior row: baseline was written to the cache.
    FirstBaselineRecorded,
    /// File content changed vs the stored baseline; cache is not updated (user must confirm).
    Mismatch {
        stored_hash: String,
        current_hash: String,
    },
}

/// Advisory-only comparison against a community manifest digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrainerHashCommunityAdvisory {
    pub expected: String,
    pub current: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrainerHashLaunchOutcome {
    pub baseline: TrainerHashBaselineResult,
    pub community_advisory: Option<TrainerHashCommunityAdvisory>,
}

/// Compares the current trainer file hash to SQLite `trainer_hash_cache` and optional community digest.
///
/// On first seen `(profile_id, file_path)`, stores the current hash as baseline. On content change
/// vs stored baseline, returns [`TrainerHashBaselineResult::Mismatch`] without overwriting the cache
/// (call [`verify_trainer_hash`] / the `verify_trainer_hash` IPC after user confirmation).
pub fn trainer_hash_launch_check(
    cache: TrainerHashCache<'_>,
    trainer_path: &Path,
    community_trainer_sha256: Option<&str>,
) -> Result<TrainerHashLaunchOutcome, MetadataStoreError> {
    let mut outcome = TrainerHashLaunchOutcome::default();
    let path = TrainerHashPath::resolve(trainer_path);
    let Some(file) = path.open() else {
        return Ok(outcome);
    };
    let stamp = FileStamp::new(file.stat())?;
    let Some(current_hash) = file.hash() else {
        outcome.baseline = TrainerHashBaselineResult::Unverifiable;
        return Ok(outcome);
    };

    if let Some(expected) = community_trainer_sha256.and_then(normalize_sha256_hex) {
        if expected != current_hash {
            outcome.community_advisory = Some(TrainerHashCommunityAdvisory {
                expected,
                current: current_hash.clone(),
            });
        }
    }

    outcome.baseline = cache
        .store
        .with_sqlite_conn("trainer hash launch check", |conn| {
            let Some(row) = cache.lookup(conn, &path)? else {
                cache.upsert(conn, &path, &stamp, &current_hash, None)?;
                return Ok(TrainerHashBaselineResult::FirstBaselineRecorded);
            };
            if row.sha256_hash != current_hash {
                return Ok(TrainerHashBaselineResult::Mismatch {
                    stored_hash: row.sha256_hash,
                    current_hash,
                });
            }
            if !stamp.matches(&row) || row.file_path != path.normalized_key() {
                if let Err(error) = cache.upsert(conn, &path, &stamp, &current_hash, Some(&row)) {
                    tracing::warn!(%error, "matched trainer hash baseline could not be refreshed");
                }
            }
            Ok(TrainerHashBaselineResult::OkMatched)
        })?;

    Ok(outcome)
}

#[cfg(test)]
mod normalize_tests {
    use super::normalize_sha256_hex;

    #[test]
    fn normalize_sha256_hex_accepts_0x_prefix() {
        let h = "ab".repeat(32);
        assert_eq!(
            normalize_sha256_hex(&format!("0x{h}")).as_deref(),
            Some(h.as_str())
        );
    }
}
