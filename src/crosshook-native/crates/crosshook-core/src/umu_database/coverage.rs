use super::{paths, CsvCoverage};
use serde::Deserialize;
use std::{
    collections::HashSet,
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
    #[serde(rename = "UMU_ID", default)]
    pub umu_id: String,
}

/// Lookup keys built from one CSV snapshot.
///
/// Upstream lists Steam titles only through `UMU_ID = umu-<steam app id>` on rows
/// of other stores (egs, gog, …); it has no `steam` store rows. A Steam lookup
/// therefore matches either a `(steam, app_id)` row or any row whose `UMU_ID`
/// is `umu-<app_id>`.
#[derive(Debug, Default)]
struct Index {
    /// `(lowercased store, codename)` of every row.
    store_codenames: HashSet<(String, String)>,
    /// Lowercased `UMU_ID` of every row that has one.
    umu_ids: HashSet<String>,
}

impl Index {
    fn covers(&self, store: &str, app_id: &str) -> bool {
        if self
            .store_codenames
            .contains(&(store.to_owned(), app_id.to_owned()))
        {
            return true;
        }
        store == STEAM_STORE
            && self
                .umu_ids
                .contains(&format!("umu-{}", app_id.to_ascii_lowercase()))
    }
}

const STEAM_STORE: &str = "steam";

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
    let store = store.unwrap_or(STEAM_STORE).trim().to_ascii_lowercase();
    with_index(|entry| {
        if entry.index.covers(&store, app_id) {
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
        entries: entry.index.store_codenames.len(),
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
    let mut out = Index::default();
    for row in rdr.deserialize::<CsvRow>() {
        let row = row?;
        out.store_codenames.insert((
            row.store.trim().to_ascii_lowercase(),
            row.codename.trim().to_string(),
        ));
        let umu_id = row.umu_id.trim();
        if !umu_id.is_empty() {
            out.umu_ids.insert(umu_id.to_ascii_lowercase());
        }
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

    // Real upstream rows: Steam titles appear only through UMU_ID on other stores.
    const FIXTURE: &str = "\
TITLE,STORE,CODENAME,UMU_ID,COMMON ACRONYM (Optional),NOTE (Optional),EXE_STRINGS (Optional)
Cyberpunk 2077,egs,Ginger,umu-1091500,,,
Cyberpunk 2077,gog,1423049311,umu-1091500,,,
";

    fn fixture_index() -> Index {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("umu-database.csv");
        writeln!(std::fs::File::create(&path).unwrap(), "{FIXTURE}").unwrap();
        load_index(&path).unwrap()
    }

    #[test]
    fn steam_app_id_matches_umu_id_on_other_store_rows() {
        assert!(fixture_index().covers("steam", "1091500"));
    }

    #[test]
    fn store_codename_rows_still_match_their_own_store() {
        let index = fixture_index();
        assert!(index.covers("egs", "Ginger"));
        assert!(index.covers("gog", "1423049311"));
    }

    #[test]
    fn umu_id_match_is_only_for_the_steam_store() {
        let index = fixture_index();
        assert!(!index.covers("gog", "1091500"));
        assert!(!index.covers("steam", "1423049311"));
        assert!(!index.covers("steam", "292030"));
    }

    #[test]
    fn rows_without_umu_id_are_indexed_by_store_and_codename() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("umu-database.csv");
        std::fs::write(&path, "TITLE,STORE,CODENAME\nSome Game,none,somegame\n").unwrap();
        let index = load_index(&path).unwrap();
        assert!(index.covers("none", "somegame"));
        assert!(index.umu_ids.is_empty());
    }
}
