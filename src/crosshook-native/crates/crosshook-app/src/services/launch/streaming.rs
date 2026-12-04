//! Child stdio tee into the launch log and the log-follow driver.
//!
//! One streaming path serves both spawn modes. When the child's stdout or
//! stderr is piped, the shared lossy byte tee
//! ([`spawn_pipe_tee`], `services/process/tee.rs`) drains both pipes into the
//! log file (one writer task, bounded channel,
//! [`PARTIAL_CAP`](crate::log_tail::PARTIAL_CAP)-bounded reads) so a pipe is
//! never left undrained — even on invalid UTF-8, where the old line-based
//! reader used to stop. Whether or not a tee is needed, [`follow_file`] tails
//! the log file and delivers coalesced [`LogBatch`]es to the sink, replacing
//! the 500 ms whole-file re-read. Neither path ever kills the child: it
//! exits on its own, or not at all.

use std::fs::File;
use std::io;
use std::path::Path;
use std::process::ExitStatus;
use std::time::Duration;

use tokio::process::Child;
use tokio_util::sync::CancellationToken;

use super::types::EventPublisher;
use crate::log_tail::{follow_file, LogBatch, TailConfig};
use crate::services::process::tee::spawn_pipe_tee;

/// How long the pipe tee may take to reach EOF after the child exited.
///
/// A descendant that outlives the child can hold the pipes open: a Proton
/// game's `wineserver` inherits the game's stdout and stderr and stays up
/// while a trainer runs in the same prefix (YAN-2835). Output the child
/// wrote before exiting is already buffered in the pipes and drains well
/// within this window; past it the session ends and the tee keeps draining
/// into the log in the background, so nothing written later is lost from
/// the file either.
pub(super) const POST_EXIT_PIPE_GRACE: Duration = Duration::from_secs(2);

/// Streams `child`'s output into `log_path` and to `sink`, then returns the
/// exit status.
///
/// If `child.stdout` or `child.stderr` is piped, one reader per pipe drains
/// raw bytes (decoding is deferred and lossy) and a single writer appends the
/// chunks to `log_path` in arrival order, so both streams interleave as one
/// log. Reads are bounded to [`PARTIAL_CAP`](crate::log_tail::PARTIAL_CAP) and forwarded byte-exact, so
/// even a newline-free stream flows in capped pieces; a write failure stops
/// file writes but never the draining, so the child can never stall on a
/// full pipe. In every mode [`follow_file`] runs concurrently, delivering
/// coalesced, lossily decoded lines to `sink`.
///
/// On exit the tee gets [`POST_EXIT_PIPE_GRACE`] to reach EOF and flush;
/// if a descendant still holds the pipes, the tee is left draining into the
/// log in the background (never aborted, so the holder does not get
/// `SIGPIPE` while CrossHook runs). Then the tail runs its bounded final drain and returns, so the
/// session ends when its own child exits. The child is never killed; with `kill_on_drop` configured, a
/// still-running child is left to the caller's `Child` drop semantics.
///
/// The service creates the log in the private log directory and passes its
/// creation handle as `log_file`, so the live tail can verify device and
/// inode before reading. `sink` must be non-blocking.
///
/// # Errors
/// Returns the I/O error of `child.wait()`. A failure of the log follow
/// (poll errors past the retry streak, or a panicked or cancelled blocking
/// read task) is logged and does not fail the call: the real exit status is
/// still returned. Pipe tee errors (open, write, reader) are likewise logged
/// and absorbed.
pub(super) async fn stream_child_log(
    child: &mut Child,
    log_path: &Path,
    log_file: &File,
    sink: impl FnMut(LogBatch) + Send,
) -> io::Result<ExitStatus> {
    let piped = child.stdout.is_some() || child.stderr.is_some();
    let writer = if piped {
        Some(spawn_pipe_tee(child, log_path).await)
    } else {
        None
    };

    let tail_cancel = CancellationToken::new();
    let tail = follow_file(
        log_path.to_path_buf(),
        log_file,
        TailConfig::default(),
        tail_cancel.clone(),
        sink,
    );
    // Drive the tail concurrently with the child so lines stream live; once
    // the child has exited and the tee has flushed, cancel the tail so its
    // bounded final drain and partial flush run before we return.
    let waiter = async {
        let status = child.wait().await;
        if let Some(writer) = writer {
            if !writer.finish_or_detach(POST_EXIT_PIPE_GRACE).await {
                tracing::info!(
                    path = %log_path.display(),
                    "launch child exited while a descendant still holds its output pipes; \
                     ending the session and teeing the rest into the log in the background"
                );
            }
        }
        tail_cancel.cancel();
        status
    };
    let (status, tail_result) = tokio::join!(waiter, tail);
    // A wait error means there is no status; surface it first. A tail error
    // still lets the session finish on the real exit status.
    let status = status?;
    if let Err(error) = tail_result {
        tracing::warn!(%error, path = %log_path.display(), "launch log follow failed");
    }
    Ok(status)
}

/// [`stream_child_log`] with the session publisher as the sink.
///
/// An I/O error yields `None` so the finalizer tears the session down with an
/// unknown exit status rather than failing the whole finalization.
pub(super) async fn stream_session(
    child: Child,
    log_path: &Path,
    log_file: &File,
    publisher: &EventPublisher,
) -> Option<ExitStatus> {
    let mut child = child;
    let publisher = publisher.clone();
    match stream_child_log(&mut child, log_path, log_file, move |batch| {
        publisher.log(batch);
    })
    .await
    {
        Ok(status) => Some(status),
        Err(error) => {
            tracing::warn!(%error, "launch log streaming failed; exit status unknown");
            None
        }
    }
}
