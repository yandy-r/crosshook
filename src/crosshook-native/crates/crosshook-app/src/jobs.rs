//! Generic supervisor for long-running work.
//!
//! [`JobRegistry::start`] runs a job closure with a [`JobContext`] and returns
//! a [`JobHandle`] already subscribed to the job's bounded event stream
//! ([`JobEvent`]: logs, progress, then exactly one `Finished`). Jobs are
//! addressed by unguessable [`JobId`]s, may hold an exclusive [`JobKey`], and
//! are cancelled cooperatively through a token derived from the registry (and,
//! for [`App::jobs`](crate::App::jobs), the app shutdown token).
//! [`supervise_child`] ties a process group to that token;
//! [`supervise_child_with_kill`] adds an immediate-kill token.
//! [`TakeOnceResults`] keeps a job's success value for a caller that takes it
//! exactly once; [`ResultWaiter`] is its awaitable, reap-on-drop side.

mod process;
mod registry;
mod results;
mod types;

pub(crate) use process::require;
pub(crate) use process::{
    create_log_file_in, kill_processes_using_prefix, processes_using_prefix,
    supervise_child_with_kill, sweep_prefix_until_clear, sweep_scope_until_clear, ChildExit,
    LogDir, PrefixSweep,
};
pub(crate) use process::{create_log_path_in, slugify_target};
pub use process::{supervise_child, DEFAULT_KILL_GRACE};
#[cfg(test)]
pub(crate) use process::{test_log_dir, unusable_log_dir};
#[cfg(test)]
pub(crate) use registry::JobRegistryConfig;
pub use registry::{JobContext, JobEvents, JobHandle, JobRegistry};
pub use results::{ResultClaim, ResultWaiter, TakeOnceResults, DEFAULT_RESULT_RETENTION};
pub use types::{JobEvent, JobEventKind, JobId, JobKey, JobProgress, JobSpec, Outcome};

#[cfg(test)]
mod tests;
