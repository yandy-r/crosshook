use std::cmp::Ordering;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use crate::discovery::matching::{token_hits, tokenize};
use crate::launch::runtime_helpers::resolve_wine_prefix_path;

const MAX_SCAN_DEPTH: usize = 8;
const MAX_VISITED_DIRECTORIES: usize = 1_024;
const MAX_SCANNED_FILES: usize = 4_096;
const MAX_RETURNED_CANDIDATES: usize = 24;

/// Directory names made only of these tokens (plus [`SKIP_DIRECTORY_QUALIFIERS`])
/// hold no game executable, so their subtrees are not scanned. Matching is by
/// whole token, never substring, so "Crash Bandicoot" or "Temple Run" are kept.
const SKIP_DIRECTORY_TERMS: &[&str] = &[
    "cache",
    "commonredist",
    "crash",
    "crashhandler",
    "crashpad",
    "crashreport",
    "crashreportclient",
    "crashreporter",
    "crashreports",
    "directx",
    "dotnet",
    "dotnetfx",
    "easyanticheat",
    "logs",
    "prereq",
    "prereqs",
    "prerequisites",
    "redist",
    "redistributable",
    "redistributables",
    "redists",
    "support",
    "temp",
    "tmp",
    "vcredist",
];

/// Tokens that may accompany a skip term without making the name a game's,
/// such as the architecture in "vcredist_x64" or "Handler" in "Crash-Handler".
const SKIP_DIRECTORY_QUALIFIERS: &[&str] = &[
    "amd64", "arm64", "handler", "report", "reporter", "reports", "win32", "win64", "x64", "x86",
];

/// Substrings that mark an executable stem as a helper rather than the game
/// ("UnityCrashHandler64", "unins000"). Stems run words together, so these are
/// matched as substrings; see [`stem_is_suspicious`] for how a game whose own
/// name contains one ("Crash Bandicoot", "Dispatch") is kept.
const SUSPICIOUS_FILE_TERMS: &[&str] = &[
    "anti-cheat",
    "anticheat",
    "bootstrap",
    "cleanup",
    "crash",
    "debug",
    "installer",
    "install",
    "launcher",
    "log",
    "patch",
    "patcher",
    "prereq",
    "redist",
    "redistributable",
    "setup",
    "unins",
    "uninstall",
    "update",
    "updater",
];

/// Directory names holding helpers rather than the game. Matched as whole
/// tokens of a directory name ("Ubisoft Game Launcher", "EasyAntiCheat_EOS"),
/// never as substrings, so "Supporters Club" or "Launchers Of Doom" are kept.
const SUSPICIOUS_PATH_TERMS: &[&str] = &[
    "anti-cheat",
    "anticheat",
    "battleye",
    "commonredist",
    "crash",
    "directx",
    "easyanticheat",
    "launcher",
    "nvidia",
    "physx",
    "prereq",
    "redist",
    "redistributable",
    "support",
    "vcredist",
];

#[derive(Debug, Clone)]
struct Candidate {
    path: PathBuf,
    score: i32,
    depth: usize,
}

pub fn discover_game_executable_candidates(
    prefix_path: &Path,
    profile_name: &str,
    display_name: &str,
    installer_path: &str,
) -> Vec<PathBuf> {
    let drive_c = resolve_wine_prefix_path(prefix_path).join("drive_c");
    if !drive_c.is_dir() {
        return Vec::new();
    }

    let target_tokens = target_tokens(profile_name, display_name);
    let installer_hint = path_stem_lower(installer_path);
    let mut state = ScanState::default();
    let mut candidates = Vec::new();
    scan_directory(
        &drive_c,
        0,
        &target_tokens,
        &installer_hint,
        &mut state,
        &mut candidates,
    );

    candidates.sort_by(compare_candidates);

    let mut seen = HashSet::new();
    let mut ranked_paths = Vec::new();
    for candidate in candidates {
        let candidate_key = candidate.path.to_string_lossy().into_owned();
        if seen.insert(candidate_key) {
            ranked_paths.push(candidate.path);
        }

        if ranked_paths.len() >= MAX_RETURNED_CANDIDATES {
            break;
        }
    }

    ranked_paths
}

#[derive(Default)]
struct ScanState {
    visited_directories: usize,
    scanned_files: usize,
}

fn scan_directory(
    directory: &Path,
    depth: usize,
    target_tokens: &[String],
    installer_hint: &str,
    state: &mut ScanState,
    candidates: &mut Vec<Candidate>,
) {
    if depth > MAX_SCAN_DEPTH
        || state.visited_directories >= MAX_VISITED_DIRECTORIES
        || state.scanned_files >= MAX_SCANNED_FILES
    {
        return;
    }

    state.visited_directories += 1;

    let mut entries = match read_directory_entries(directory) {
        Some(entries) => entries,
        None => return,
    };

    entries.sort_by(|left, right| {
        let left_name = left.file_name().to_string_lossy().to_lowercase();
        let right_name = right.file_name().to_string_lossy().to_lowercase();
        left_name.cmp(&right_name)
    });

    for entry in entries {
        if state.visited_directories >= MAX_VISITED_DIRECTORIES
            || state.scanned_files >= MAX_SCANNED_FILES
        {
            return;
        }

        let path = entry.path();
        let file_name = entry.file_name();

        if path.is_dir() {
            if should_skip_directory(&file_name) {
                continue;
            }

            scan_directory(
                &path,
                depth + 1,
                target_tokens,
                installer_hint,
                state,
                candidates,
            );
            continue;
        }

        if !is_windows_executable(&path) {
            continue;
        }

        state.scanned_files += 1;
        if state.scanned_files > MAX_SCANNED_FILES {
            return;
        }

        let score = score_candidate(&path, depth, target_tokens, installer_hint);
        candidates.push(Candidate { path, score, depth });
    }
}

fn compare_candidates(left: &Candidate, right: &Candidate) -> Ordering {
    right
        .score
        .cmp(&left.score)
        .then_with(|| left.depth.cmp(&right.depth))
        .then_with(|| {
            left.path
                .to_string_lossy()
                .cmp(&right.path.to_string_lossy())
        })
}

fn read_directory_entries(directory: &Path) -> Option<Vec<fs::DirEntry>> {
    let entries = fs::read_dir(directory).ok()?;
    Some(entries.filter_map(Result::ok).collect())
}

fn score_candidate(
    path: &Path,
    depth: usize,
    target_tokens: &[String],
    installer_hint: &str,
) -> i32 {
    let stem = path_stem_lower(path);
    let path_string = path.to_string_lossy().to_lowercase();
    let path_segments = path_segments_lower(path);
    let suspicious_stem = stem_is_suspicious(&stem, target_tokens);

    let mut score = 20;

    if !installer_hint.is_empty() && (stem == installer_hint || stem.contains(installer_hint)) {
        score -= 150;
    }

    if suspicious_stem {
        score -= 120;
    }

    if directories_are_suspicious(path, target_tokens)
        || stem_has_term(&stem, SUSPICIOUS_PATH_TERMS, target_tokens)
    {
        score -= 90;
    }

    let stem_token_hits = token_hits(&stem, target_tokens);
    if stem_token_hits > 0 {
        score += 40 + (stem_token_hits as i32 * 12);
    }

    let path_token_hits = path_segments
        .iter()
        .map(|segment| token_hits(segment, target_tokens))
        .sum::<usize>();
    if path_token_hits > 0 {
        score += (path_token_hits as i32) * 4;
    }

    if !suspicious_stem {
        score += 8;
    }

    if depth <= 2 {
        score += 12 - (depth as i32 * 2);
    } else if depth <= 4 {
        score += 4;
    }

    if path_string.contains("program files") {
        score += 4;
    }

    if stem.len() > 3 {
        score += 1;
    }

    score
}

/// True when the lowercase stem contains a [`SUSPICIOUS_FILE_TERMS`] substring
/// that is not part of the game's own name. When the stem names the game
/// through a target token that is not itself a suspicious term, a suspicious
/// match lying wholly inside an occurrence of a target token is ignored:
/// "CrashBandicootNSaneTrilogy" for "Crash Bandicoot" or "Dispatch" (`patch`)
/// are not suspicious, while "CrashBandicootLauncher", "UnityCrashHandler64"
/// (whose only hit, "crash", is a suspicious term) and "vc_redist" beside
/// "Red Dead Redemption" (`red` covers only part of `redist`) still are.
fn stem_is_suspicious(stem: &str, target_tokens: &[String]) -> bool {
    stem_has_term(stem, SUSPICIOUS_FILE_TERMS, target_tokens)
}

/// True when the lowercase stem contains one of `terms` outside the game's own
/// name, by the rule [`stem_is_suspicious`] describes.
fn stem_has_term(stem: &str, terms: &[&str], target_tokens: &[String]) -> bool {
    let names_game = target_tokens
        .iter()
        .any(|token| !terms.contains(&token.as_str()) && stem.contains(token.as_str()));
    terms.iter().any(|term| {
        stem.match_indices(term).any(|(start, _)| {
            !(names_game && within_target_token(stem, start, start + term.len(), target_tokens))
        })
    })
}

/// True when `stem[start..end]` lies inside one occurrence of a target token.
fn within_target_token(stem: &str, start: usize, end: usize, target_tokens: &[String]) -> bool {
    target_tokens.iter().any(|token| {
        stem.match_indices(token.as_str())
            .any(|(token_start, _)| token_start <= start && end <= token_start + token.len())
    })
}

/// True when a directory above the executable is named by a
/// [`SUSPICIOUS_PATH_TERMS`] entry as a whole token (or token run, for
/// "anti-cheat"). Terms that are also target tokens are ignored, so the
/// "Crash Bandicoot" folder does not count as a crash folder.
fn directories_are_suspicious(path: &Path, target_tokens: &[String]) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    let terms: Vec<String> = SUSPICIOUS_PATH_TERMS
        .iter()
        .filter(|term| !target_tokens.iter().any(|token| token == *term))
        .map(|term| format!("-{}-", tokenize(term).join("-")))
        .collect();
    parent.components().any(|component| {
        let tokens = tokenize(&component.as_os_str().to_string_lossy());
        if tokens.is_empty() {
            return false;
        }
        let joined = format!("-{}-", tokens.join("-"));
        terms.iter().any(|term| joined.contains(term.as_str()))
    })
}

fn target_tokens(profile_name: &str, display_name: &str) -> Vec<String> {
    let mut tokens = tokenize(profile_name);
    tokens.extend(tokenize(display_name));
    tokens.retain(|token| !is_generic_install_token(token));
    tokens.sort();
    tokens.dedup();
    tokens
}

fn is_generic_install_token(token: &str) -> bool {
    matches!(
        token,
        "and"
            | "deluxe"
            | "edition"
            | "game"
            | "installer"
            | "install"
            | "launcher"
            | "of"
            | "setup"
            | "the"
            | "ultimate"
            | "upgrade"
    )
}

fn path_segments_lower(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|component| component.as_os_str().to_str())
        .map(str::to_lowercase)
        .collect()
}

fn path_stem_lower<T: AsRef<OsStr>>(path: T) -> String {
    let path = Path::new(path.as_ref());
    path.file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_lowercase()
}

fn is_windows_executable(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
}

/// True when the directory name is only skip terms, qualifiers and version
/// numbers, with at least one skip term ("_CommonRedist", "vcredist_x64",
/// "DirectX 9", "Logs"). A name with any other word is a game's own folder.
fn should_skip_directory(name: &OsStr) -> bool {
    let tokens = tokenize(&name.to_string_lossy());
    let has_skip_term = tokens
        .iter()
        .any(|token| SKIP_DIRECTORY_TERMS.contains(&token.as_str()));
    has_skip_term
        && tokens.iter().all(|token| {
            SKIP_DIRECTORY_TERMS.contains(&token.as_str())
                || SKIP_DIRECTORY_QUALIFIERS.contains(&token.as_str())
                || token.chars().all(|character| character.is_ascii_digit())
        })
}

#[cfg(test)]
#[path = "discovery_tests.rs"]
mod tests;
