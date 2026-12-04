//! Recognize Git-generated legacy clones without running Git or moving the cache.

use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use super::types::CommunityTapWorkspace;
use super::validation::is_valid_git_sha;

pub(super) fn matches_checkout(path: &Path, workspace: &CommunityTapWorkspace) -> bool {
    let git = path.join(".git");
    if ![path, git.as_path()]
        .into_iter()
        .all(|dir| fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir()))
    {
        return false;
    }
    let Some(config) = read_git_file(&git.join("config"), 64 * 1024) else {
        return false;
    };
    let Some((url, fetch)) = clone_origin(&config) else {
        return false;
    };
    let expected_url = &workspace.subscription.url;
    // Git may quote a value containing a comment delimiter and escape quotes
    // or backslashes. Match its generated representation without loading config includes.
    let escaped = expected_url.replace('\\', "\\\\").replace('"', "\\\"");
    if url != escaped && url != format!("\"{escaped}\"") {
        return false;
    }

    let branch = workspace.branch();
    let branch_ref = format!("refs/heads/{branch}");
    let tag_ref = format!("refs/tags/{branch}");
    let tracks_branch = fetch == format!("+{branch_ref}:refs/remotes/origin/{branch}");
    let tracks_tag = fetch == format!("+{tag_ref}:{tag_ref}");
    if !tracks_branch && !tracks_tag {
        return false;
    }

    let Some(head) = read_git_file(&git.join("HEAD"), 1024) else {
        return false;
    };
    let head = head.trim();
    let detached = matches!(head.len(), 40 | 64) && is_valid_git_sha(head);
    match workspace.subscription.pinned_commit.as_deref() {
        Some(pin) => detached && is_valid_git_sha(pin) && pin_matches_head(pin, head),
        None if tracks_tag => detached && tag_matches_head(&git, &tag_ref, head),
        None => head == format!("ref: {branch_ref}"),
    }
}

fn tag_matches_head(git: &Path, tag_ref: &str, head: &str) -> bool {
    if tag_ref
        .split('/')
        .any(|part| part.is_empty() || part.starts_with('.'))
    {
        return false;
    }
    // Loose refs take precedence. A packed peel is useful only for the same object.
    let loose_path = git.join(tag_ref);
    let loose = match fs::symlink_metadata(&loose_path) {
        Ok(_) => match read_git_file(&loose_path, 1024) {
            Some(oid) => Some(oid),
            None => return false,
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return false,
    };
    let loose = loose.as_deref().map(str::trim);
    if loose == Some(head) {
        return true;
    }
    let Some(packed) = read_git_file(&git.join("packed-refs"), 1024 * 1024) else {
        return false;
    };
    let mut lines = packed.lines();
    let Some((object, _)) = lines
        .by_ref()
        .filter_map(|line| line.split_once(' '))
        .find(|(_, name)| *name == tag_ref)
    else {
        return false;
    };
    if loose.is_some_and(|oid| oid != object) {
        return false;
    }
    let commit = lines.next().and_then(|line| line.strip_prefix('^'));
    commit.unwrap_or(object) == head
}

pub(crate) fn pin_matches_head(pin: &str, head: &str) -> bool {
    head.get(..pin.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(pin))
}

fn read_git_file(path: &Path, limit: u64) -> Option<String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > limit {
        return None;
    }
    let mut data = String::new();
    file.take(limit + 1).read_to_string(&mut data).ok()?;
    (data.len() as u64 <= limit).then_some(data)
}

fn clone_origin(config: &str) -> Option<(&str, &str)> {
    let mut in_origin = false;
    let mut url = None;
    let mut fetch = None;
    for line in config.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        let trailing_slashes = line.bytes().rev().take_while(|byte| *byte == b'\\').count();
        if !trailing_slashes.is_multiple_of(2) {
            return None;
        }
        if line.starts_with('[') {
            if line.to_ascii_lowercase().starts_with("[include") {
                return None;
            }
            in_origin = line == "[remote \"origin\"]";
        } else if in_origin {
            let (key, value) = line.split_once('=')?;
            let slot = match key.trim().to_ascii_lowercase().as_str() {
                "url" => &mut url,
                "fetch" => &mut fetch,
                _ => continue,
            };
            if slot.replace(value.trim()).is_some() {
                return None;
            }
        }
    }
    Some((url?, fetch?))
}
