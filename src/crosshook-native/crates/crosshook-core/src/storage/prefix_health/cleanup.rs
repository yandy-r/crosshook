use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use nix::errno::Errno;
use nix::sys::stat::SFlag;

use crate::fs_util::pinned_entry::{absolute_cleanup_path, PinnedEntry};

use super::constants::STAGED_TRAINERS_RELATIVE;
use super::discovery::{collect_referenced_profiles, trust_anchor_prefixes};
use super::types::{
    PrefixCleanupResult, PrefixCleanupSkipped, PrefixCleanupTarget, PrefixCleanupTargetKind,
    PrefixReference,
};

#[cfg(test)]
mod tests;

#[derive(Debug)]
struct CleanupRejection {
    reason: &'static str,
}

impl CleanupRejection {
    fn new(reason: &'static str) -> Self {
        Self { reason }
    }
}

fn skip(result: &mut PrefixCleanupResult, target: &PrefixCleanupTarget, reason: &str) {
    result.skipped.push(PrefixCleanupSkipped {
        target: target.clone(),
        reason: reason.to_string(),
    });
}

/// Rejects the staged target unless it is an immediate child of the staged
/// root and both are strict descendants of the resolved prefix (never equal).
fn ensure_staged_target_layout(
    resolved_prefix: &Path,
    staged_root: &Path,
    target: &Path,
) -> Result<(), CleanupRejection> {
    if target == staged_root || target == resolved_prefix {
        return Err(CleanupRejection::new(
            "target is a cleanup root; refusing cleanup",
        ));
    }
    if target.parent() != Some(staged_root) {
        return Err(CleanupRejection::new(
            "target is not an immediate child of the staged trainers root",
        ));
    }
    Ok(())
}

/// Trusted roots from the reference inventory: the parent of each
/// trust-anchor prefix (`runtime.prefix_path` references only), or the
/// compatdata root (grandparent) when it ends in `pfx`. Steam compat-data
/// references never establish trust. Never derived from the request.
fn canonical_trusted_roots(trust_anchors: &[String]) -> Result<Vec<PathBuf>, CleanupRejection> {
    let mut roots = Vec::new();
    let mut any_derived = false;
    for key in trust_anchors {
        let referenced_path = Path::new(key);
        let derived = if referenced_path.file_name().and_then(|v| v.to_str()) == Some("pfx") {
            referenced_path.parent().and_then(Path::parent)
        } else {
            referenced_path.parent()
        };
        let Some(root) = derived else { continue };
        any_derived = true;
        if let Ok(canonical) = fs::canonicalize(root) {
            if !roots.contains(&canonical) {
                roots.push(canonical);
            }
        }
    }
    if any_derived && roots.is_empty() {
        return Err(CleanupRejection::new(
            "failed to canonicalize trusted prefix root",
        ));
    }
    Ok(roots)
}

fn is_strict_descendant(path: &Path, root: &Path) -> bool {
    path != root && path.starts_with(root)
}

/// Authorizes a canonical prefix against the reference inventory: either it
/// is itself an explicitly referenced prefix, or it lies strictly inside a
/// trusted root derived from the inventory. The cleanup request is never
/// used to establish trust; an empty inventory authorizes nothing.
fn authorize_prefix_against_inventory(
    referenced: &BTreeMap<String, Vec<String>>,
    trust_anchors: &[String],
    canonical_prefix: &Path,
) -> Result<(), CleanupRejection> {
    if is_referenced(referenced, canonical_prefix) {
        return Ok(());
    }
    let trusted_roots = canonical_trusted_roots(trust_anchors)?;
    if trusted_roots
        .iter()
        .any(|root| is_strict_descendant(canonical_prefix, root))
    {
        return Ok(());
    }
    Err(CleanupRejection::new(
        "resolved prefix is not strictly inside a trusted prefix root",
    ))
}

pub fn cleanup_prefix_storage(
    references: &[PrefixReference],
    targets: &[PrefixCleanupTarget],
) -> PrefixCleanupResult {
    let mut result = PrefixCleanupResult::default();
    let referenced = collect_referenced_profiles(references);
    let trust_anchors = trust_anchor_prefixes(references);

    for target in targets {
        match target.kind {
            PrefixCleanupTargetKind::OrphanPrefix => {
                cleanup_orphan_prefix(&referenced, &trust_anchors, target, &mut result);
            }
            PrefixCleanupTargetKind::StaleStagedTrainer => {
                cleanup_stale_staged_trainer(&referenced, &trust_anchors, target, &mut result);
            }
        }
    }

    result
}

fn cleanup_orphan_prefix(
    referenced: &BTreeMap<String, Vec<String>>,
    trust_anchors: &[String],
    target: &PrefixCleanupTarget,
    result: &mut PrefixCleanupResult,
) {
    let entry = (|| {
        let prefix = cleanup_path(&target.resolved_prefix_path)?;
        if is_referenced(referenced, &prefix) {
            return Err(CleanupRejection::new(
                "prefix is still referenced by at least one profile",
            ));
        }

        let pinned = pin_target(target, "target no longer exists", None)?;
        if target_kind(&pinned)? != SFlag::S_IFDIR {
            return Err(CleanupRejection::new(
                "target is not a directory; refusing cleanup",
            ));
        }
        if pinned.path() != prefix {
            return Err(CleanupRejection::new(
                "target path does not match resolved prefix path",
            ));
        }
        pinned
            .require_subdirectories(&["drive_c", "CrossHook"])
            .map_err(|(index, error)| match (index, error) {
                (_, Errno::ELOOP) => pin_rejection(error),
                (0, Errno::ENOENT | Errno::ENOTDIR) => CleanupRejection::new(
                    "target does not look like a wine prefix (missing drive_c)",
                ),
                (_, Errno::ENOENT | Errno::ENOTDIR) => {
                    CleanupRejection::new("prefix is not marked as crosshook-managed")
                }
                _ => pin_rejection(error),
            })?;
        let roots = canonical_trusted_roots(trust_anchors)?;
        if !roots.iter().any(|root| is_strict_descendant(&prefix, root)) {
            return Err(CleanupRejection::new(
                "target is not strictly inside a trusted prefix root",
            ));
        }
        Ok(pinned)
    })();
    finish_cleanup(result, target, entry, "failed to delete orphan prefix");
}

fn cleanup_stale_staged_trainer(
    referenced: &BTreeMap<String, Vec<String>>,
    trust_anchors: &[String],
    target: &PrefixCleanupTarget,
    result: &mut PrefixCleanupResult,
) {
    let entry = (|| {
        let prefix = cleanup_path(&target.resolved_prefix_path)?;
        let staged_root = prefix.join(STAGED_TRAINERS_RELATIVE);
        let pinned = pin_target(
            target,
            "staged trainer entry no longer exists",
            Some(&staged_root),
        )?;
        if !matches!(target_kind(&pinned)?, SFlag::S_IFDIR | SFlag::S_IFREG) {
            return Err(CleanupRejection::new(
                "target is not a file or directory; refusing cleanup",
            ));
        }
        ensure_staged_target_layout(&prefix, &staged_root, pinned.path())?;
        authorize_prefix_against_inventory(referenced, trust_anchors, &prefix)?;
        Ok(pinned)
    })();
    finish_cleanup(
        result,
        target,
        entry,
        "failed to delete staged trainer entry",
    );
}

fn cleanup_path(raw: &str) -> Result<PathBuf, CleanupRejection> {
    absolute_cleanup_path(Path::new(raw)).map_err(pin_rejection)
}

fn is_referenced(referenced: &BTreeMap<String, Vec<String>>, prefix: &Path) -> bool {
    // The inventory stores normalized paths as lossy UTF-8.
    referenced.contains_key(prefix.to_string_lossy().as_ref())
}

fn pin_target(
    target: &PrefixCleanupTarget,
    missing: &'static str,
    staged_root: Option<&Path>,
) -> Result<PinnedEntry, CleanupRejection> {
    PinnedEntry::open(Path::new(&target.target_path)).map_err(|error| match error {
        Errno::ENOENT => CleanupRejection::new(missing),
        Errno::ELOOP
            if staged_root.is_some_and(|path| {
                fs::symlink_metadata(path).is_ok_and(|stat| stat.is_symlink())
            }) =>
        {
            CleanupRejection::new("staged trainers root is a symlink; refusing cleanup")
        }
        _ => pin_rejection(error),
    })
}

fn pin_rejection(error: Errno) -> CleanupRejection {
    CleanupRejection::new(match error {
        Errno::ELOOP => "intermediate path component is a symlink; refusing cleanup",
        Errno::ENOTDIR => "intermediate path component is not a directory; refusing cleanup",
        _ => "intermediate path component could not be verified; refusing cleanup",
    })
}

fn target_kind(entry: &PinnedEntry) -> Result<SFlag, CleanupRejection> {
    let kind = entry.file_type().map_err(pin_rejection)?;
    if kind == SFlag::S_IFLNK {
        return Err(CleanupRejection::new(
            "target is a symlink; refusing cleanup",
        ));
    }
    Ok(kind)
}

fn finish_cleanup(
    result: &mut PrefixCleanupResult,
    target: &PrefixCleanupTarget,
    entry: Result<PinnedEntry, CleanupRejection>,
    failure_message: &'static str,
) {
    let pinned = match entry {
        Ok(entry) => entry,
        Err(rejection) => {
            skip(result, target, rejection.reason);
            return;
        }
    };
    match pinned.remove() {
        Ok(bytes) => {
            result.deleted.push(target.clone());
            result.reclaimed_bytes = result.reclaimed_bytes.saturating_add(bytes);
        }
        Err(error) => {
            tracing::warn!(%error, "{failure_message}");
            skip(result, target, failure_message);
        }
    }
}
