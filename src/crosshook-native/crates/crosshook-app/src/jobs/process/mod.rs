//! Child-process supervision and process-related helpers moved from the Tauri
//! shell: log-file creation, target slugs, and the Wine-prefix `/proc` scan.

mod host_sweep;
mod logs;
mod supervise;
mod sweep;

pub(crate) use logs::describe_log_failure;
pub use logs::{slugify_target, LogDir};
#[cfg(test)]
pub(crate) use logs::{test_log_dir, unusable_log_dir};
pub use supervise::{supervise_child, supervise_child_with_kill, ChildExit, DEFAULT_KILL_GRACE};
pub use sweep::{
    kill_processes_using_prefix, processes_using_prefix, sweep_prefix_until_clear,
    sweep_scope_until_clear, PrefixSweep,
};

#[cfg(test)]
mod tests;
