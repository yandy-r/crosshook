//! Heuristic detection of a game's Windows executable inside its install
//! directory. The walk is bounded in depth and entry count and never follows
//! symlinks.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};

/// Directory levels inspected below the install directory (its children are depth 1).
const MAX_DEPTH: usize = 4;
/// Total directory entries inspected before the walk stops.
const MAX_ENTRIES: usize = 4000;

/// Shortest normalized stem that may match by being contained in a target name.
const MIN_CONTAINED_STEM_LEN: usize = 3;

const SKIPPED_DIR_NAMES: &[&str] = &[
    "_commonredist",
    "commonredist",
    "redist",
    "redistributables",
    "directx",
    "vcredist",
    "dotnet",
    "support",
    "__installer",
    "installer",
    "easyanticheat",
    "battleye",
    "engine",
];

const DENIED_STEM_PREFIXES: &[&str] = &[
    "unins",
    "ue4prereq",
    "ueprereq",
    "easyanticheat",
    "beservice",
    "vc_redist",
    "dotnet",
];
const DENIED_STEM_FRAGMENTS: &[&str] = &[
    "setup", "redist", "crash", "report", "install", "helper", "updater",
];
const DENIED_STEMS: &[&str] = &["dxwebsetup", "start_protected_game"];
const STRIPPED_NAME_PARTS: &[&str] = &["win64", "shipping", "x64"];

/// Outcome of looking for a game's Windows executable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ExecutableDetection {
    /// One executable won.
    Detected(PathBuf),
    /// Windows executables exist but none (or several) could be chosen.
    Ambiguous,
    /// No `.exe` file at all: most likely a native Linux game.
    NoWindowsExecutable,
}

struct Candidate {
    path: PathBuf,
    depth: usize,
    name_matched: bool,
}

struct Walk {
    candidates: Vec<Candidate>,
    saw_any_exe: bool,
    /// The entry cap cut the walk short, so unseen executables may exist.
    truncated: bool,
}

/// Finds the game executable under `install_dir`.
///
/// Candidates exclude installers, crash reporters, redistributables and
/// anti-cheat launchers; the looser fragment denylist is waived for names that
/// match the game. With several candidates the one whose normalized name
/// matches the game or install directory name wins; remaining ties go to the
/// unique shallowest, otherwise the result is [`ExecutableDetection::Ambiguous`].
/// A walk cut short by the entry cap only trusts a unique name match.
pub(super) fn detect_game_executable(
    install_dir: &Path,
    game_name: &str,
    install_dir_name: &str,
) -> ExecutableDetection {
    let targets = [normalize_name(game_name), normalize_name(install_dir_name)];
    let walk = collect_candidates(install_dir, &targets);

    let matching: Vec<&Candidate> = walk
        .candidates
        .iter()
        .filter(|candidate| candidate.name_matched)
        .collect();

    if walk.truncated {
        return match matching.as_slice() {
            [only] => ExecutableDetection::Detected(only.path.clone()),
            _ => ExecutableDetection::Ambiguous,
        };
    }
    if !walk.saw_any_exe {
        return ExecutableDetection::NoWindowsExecutable;
    }

    let pool: Vec<&Candidate> = if matching.is_empty() {
        walk.candidates.iter().collect()
    } else {
        matching
    };
    match unique_shallowest(&pool) {
        Some(candidate) => ExecutableDetection::Detected(candidate.path.clone()),
        None => ExecutableDetection::Ambiguous,
    }
}

fn collect_candidates(install_dir: &Path, targets: &[String; 2]) -> Walk {
    let mut walk = Walk {
        candidates: Vec::new(),
        saw_any_exe: false,
        truncated: false,
    };
    let mut inspected = 0usize;
    let mut queue = VecDeque::from([(install_dir.to_path_buf(), 1usize)]);

    while let Some((dir, depth)) = queue.pop_front() {
        let Ok(read_dir) = fs::read_dir(&dir) else {
            continue;
        };
        // Bound the read itself so a huge directory is never fully collected.
        let remaining = MAX_ENTRIES - inspected;
        let mut entries: Vec<_> = read_dir.flatten().take(remaining + 1).collect();
        if entries.len() > remaining {
            entries.truncate(remaining);
            walk.truncated = true;
        }
        entries.sort_by_key(fs::DirEntry::file_name);
        inspected += entries.len();

        for entry in entries {
            // `DirEntry::file_type` does not follow symlinks; links are skipped entirely.
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let file_name = entry.file_name().to_string_lossy().into_owned();

            if file_type.is_dir() {
                if depth < MAX_DEPTH && !is_skipped_dir(&file_name) {
                    queue.push_back((entry.path(), depth + 1));
                }
                continue;
            }
            if !file_type.is_file() {
                continue;
            }

            let path = entry.path();
            let is_exe = path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
            if !is_exe {
                continue;
            }
            walk.saw_any_exe = true;

            let stem = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let name_matched = name_matches(&normalize_name(&stem), targets);
            if is_hard_denied_stem(&stem) || (!name_matched && has_denied_fragment(&stem)) {
                continue;
            }
            walk.candidates.push(Candidate {
                path,
                depth,
                name_matched,
            });
        }

        if walk.truncated {
            break;
        }
    }

    walk
}

fn is_skipped_dir(name: &str) -> bool {
    name.starts_with('.') || SKIPPED_DIR_NAMES.contains(&name.to_lowercase().as_str())
}

/// Exact and prefix denies (installers, anti-cheat, redistributables) that
/// apply even to a name match.
fn is_hard_denied_stem(lowercase_stem: &str) -> bool {
    DENIED_STEMS.contains(&lowercase_stem)
        || DENIED_STEM_PREFIXES
            .iter()
            .any(|prefix| lowercase_stem.starts_with(prefix))
}

/// Loose denies (`setup`, `crash`, ...) that only apply to names not matching the game.
fn has_denied_fragment(lowercase_stem: &str) -> bool {
    DENIED_STEM_FRAGMENTS
        .iter()
        .any(|fragment| lowercase_stem.contains(fragment))
}

/// Lowercase alphanumerics only, without `win64` / `shipping` / `x64` parts.
fn normalize_name(name: &str) -> String {
    let mut normalized: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|character| character.to_ascii_lowercase())
        .collect();
    for part in STRIPPED_NAME_PARTS {
        normalized = normalized.replace(part, "");
    }
    normalized
}

/// Equality always matches; containment needs a stem of at least
/// [`MIN_CONTAINED_STEM_LEN`] characters so short stems (`ue`) do not match by accident.
fn name_matches(normalized_stem: &str, targets: &[String; 2]) -> bool {
    !normalized_stem.is_empty()
        && targets.iter().any(|target| {
            target == normalized_stem
                || (normalized_stem.len() >= MIN_CONTAINED_STEM_LEN
                    && target.contains(normalized_stem))
        })
}

fn unique_shallowest<'a>(pool: &[&'a Candidate]) -> Option<&'a Candidate> {
    let shallowest = pool.iter().map(|candidate| candidate.depth).min()?;
    let mut at_depth = pool
        .iter()
        .filter(|candidate| candidate.depth == shallowest);
    let first = at_depth.next()?;
    at_depth.next().is_none().then_some(*first)
}
