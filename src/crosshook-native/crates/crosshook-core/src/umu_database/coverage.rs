use super::{paths, CsvCoverage};
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::SystemTime,
};

// Upstream schema verified 2026-04-14 against
// https://raw.githubusercontent.com/Open-Wine-Components/umu-database/main/umu-database.csv
// TITLE,STORE,CODENAME,UMU_ID,COMMON ACRONYM (Optional),NOTE (Optional),EXE_STRINGS (Optional)
// Fields mirror the upstream CSV schema; not all are accessed at runtime.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct CsvRow {
    #[serde(rename = "STORE")]
    pub store: String,
    #[serde(rename = "CODENAME")]
    pub codename: String,
}

type Index = HashMap<(String, String), CsvRow>;

struct CacheEntry {
    path: PathBuf,
    mtime: SystemTime,
    /// File size in bytes (with mtime) for cache invalidation on coarse-mtime filesystems.
    size: u64,
    index: Index,
}
static CACHE: OnceLock<Mutex<Option<CacheEntry>>> = OnceLock::new();

pub fn check_coverage(app_id: &str, store: Option<&str>) -> CsvCoverage {
    let app_id = app_id.trim();
    if app_id.is_empty() {
        return CsvCoverage::Unknown;
    }
    let store = store.unwrap_or("steam").to_ascii_lowercase();
    with_index(|entry| {
        if entry.index.contains_key(&(store, app_id.to_owned())) {
            CsvCoverage::Found
        } else {
            CsvCoverage::Missing
        }
    })
    .unwrap_or(CsvCoverage::Unknown)
}

/// The effective CSV snapshot, whether downloaded by CrossHook or installed locally.
pub struct DatabaseSnapshot {
    pub updated_at: SystemTime,
    pub downloaded: bool,
    pub entries: usize,
}

pub fn database_snapshot() -> Option<DatabaseSnapshot> {
    let cache_path = paths::cache_path();
    with_index(|entry| DatabaseSnapshot {
        updated_at: entry.mtime,
        downloaded: cache_path.as_ref() == Some(&entry.path),
        entries: entry.index.len(),
    })
}

fn with_index<T>(read: impl FnOnce(&CacheEntry) -> T) -> Option<T> {
    let path = paths::resolve_umu_database_path()?;
    let mutex = CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let metadata = fs::metadata(&path).ok()?;
    let mtime = metadata.modified().ok()?;
    let size = metadata.len();

    if guard
        .as_ref()
        .is_none_or(|entry| entry.path != path || entry.mtime != mtime || entry.size != size)
    {
        match load_index(&path) {
            Ok(index) => {
                *guard = Some(CacheEntry {
                    path,
                    mtime,
                    size,
                    index,
                });
            }
            Err(err) => {
                tracing::warn!(path = %path.display(), %err, "failed to parse umu-database CSV");
                *guard = None;
            }
        }
    }
    guard.as_ref().map(read)
}

fn load_index(path: &Path) -> csv::Result<Index> {
    let mut rdr = csv::ReaderBuilder::new()
        .flexible(true)
        .has_headers(true)
        .from_path(path)?;
    let mut out = HashMap::new();
    for row in rdr.deserialize::<CsvRow>() {
        let row = row?;
        let key = (
            row.store.trim().to_ascii_lowercase(),
            row.codename.trim().to_string(),
        );
        out.insert(key, row);
    }
    Ok(out)
}

#[cfg(test)]
pub fn clear_cache_for_test() {
    if let Some(mutex) = CACHE.get() {
        *mutex.lock().expect("lock") = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const FIXTURE: &str = "\
TITLE,STORE,CODENAME,UMU_ID,COMMON ACRONYM (Optional),NOTE (Optional),EXE_STRINGS (Optional)
Ghost of Tsushima,steam,546590,umu-546590,GoT,,ghostoftsushima.exe
Resident Evil 4 Remake,steam,2050650,umu-2050650,RE4R,,re4.exe
";

    #[test]
    fn index_contains_fixture_entry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("umu-database.csv");
        writeln!(std::fs::File::create(&path).unwrap(), "{FIXTURE}").unwrap();
        let index = load_index(&path).unwrap();
        assert!(index.contains_key(&("steam".to_string(), "546590".to_string())));
    }
}
