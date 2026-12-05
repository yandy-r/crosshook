use std::fs;
use std::path::Path;

use super::descendants::collect_descendant_pids;
use super::TASK_COMM_LEN;

/// Command names a gamescope compositor process can report: `gamescope`
/// right after `exec`, then `gamescope-wl` once gamescope (3.13 and later)
/// renames its main thread, which `ps -o comm=` and `/proc/<pid>/stat` show.
/// Exact names only, so helper processes such as `gamescopereaper` and
/// thread names such as `gamescope-xwm` never match.
const GAMESCOPE_COMMS: [&str; 2] = ["gamescope", "gamescope-wl"];

pub(super) fn is_gamescope_comm(comm: &str) -> bool {
    GAMESCOPE_COMMS.contains(&comm)
}

pub(super) fn process_name_candidates(exe_name: &str) -> Vec<String> {
    let name = exe_name.trim();
    if name.is_empty() {
        return Vec::new();
    }

    let mut candidates = vec![name.to_string()];
    if let Some(stripped) = name
        .strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".EXE"))
    {
        candidates.push(stripped.to_string());
    }
    candidates
}

pub(super) fn process_matches_candidates(pid: u32, candidates: &[String]) -> bool {
    let pid_path = format!("/proc/{pid}");
    process_path_matches_candidates(Path::new(&pid_path), candidates)
}

pub(super) fn process_path_matches_candidates(pid_path: &Path, candidates: &[String]) -> bool {
    let Ok(comm) = fs::read_to_string(pid_path.join("comm")) else {
        return false;
    };
    let comm = comm.trim_end_matches('\n');
    if candidates.iter().any(|candidate| candidate == comm) {
        return true;
    }

    if comm.len() != TASK_COMM_LEN {
        return false;
    }

    let Ok(cmdline) = fs::read_to_string(pid_path.join("cmdline")) else {
        return false;
    };
    comm_matches_candidates(comm, Some(cmdline.as_str()), candidates)
}

pub(super) fn comm_matches_candidates(
    comm: &str,
    cmdline: Option<&str>,
    candidates: &[String],
) -> bool {
    if candidates.iter().any(|candidate| candidate == comm) {
        return true;
    }

    if comm.len() != TASK_COMM_LEN {
        return false;
    }

    let Some(cmdline) = cmdline else {
        return false;
    };
    let argv0 = cmdline.split('\0').next().unwrap_or("");
    let basename = argv0.rsplit('/').next().unwrap_or(argv0);
    let basename = basename.rsplit('\\').next().unwrap_or(basename);
    candidates.iter().any(|candidate| candidate == basename)
}

pub(super) fn is_pid_alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

pub(super) fn is_descendant_process_running(root_pid: u32, exe_name: &str) -> bool {
    let candidates = process_name_candidates(exe_name);
    if candidates.is_empty() {
        return false;
    }

    collect_descendant_pids(root_pid)
        .into_iter()
        .any(|pid| process_matches_candidates(pid, &candidates))
}
