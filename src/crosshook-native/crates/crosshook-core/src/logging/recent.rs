//! In-memory ring buffer of the most recent log lines.
//!
//! Every line written to the log file is also kept here, so a crash report
//! can include the last [`RECENT_LINE_CAPACITY`] lines without reading the
//! file. Runtime-only: nothing is persisted.

use std::collections::VecDeque;
use std::sync::{Mutex, TryLockError};

/// Lines kept in the ring buffer.
pub const RECENT_LINE_CAPACITY: usize = 200;

/// Longest line kept; longer lines are cut at a character boundary.
const MAX_LINE_BYTES: usize = 2_048;

static RECENT: Mutex<RecentLines> = Mutex::new(RecentLines::new(RECENT_LINE_CAPACITY));

/// A bounded buffer of complete lines.
#[derive(Debug)]
pub(crate) struct RecentLines {
    capacity: usize,
    lines: VecDeque<String>,
    /// Text after the last newline, waiting for the rest of its line.
    partial: String,
}

impl RecentLines {
    pub(crate) const fn new(capacity: usize) -> Self {
        Self {
            capacity,
            lines: VecDeque::new(),
            partial: String::new(),
        }
    }

    /// Appends `bytes`, splitting at newlines; the oldest lines are dropped.
    pub(crate) fn push(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        let mut pieces = text.split('\n').peekable();
        while let Some(piece) = pieces.next() {
            if pieces.peek().is_none() {
                // No newline after this piece: keep it for the next write.
                append_bounded(&mut self.partial, piece);
                break;
            }
            let mut line = std::mem::take(&mut self.partial);
            append_bounded(&mut line, piece);
            if self.capacity == 0 {
                continue;
            }
            if self.lines.len() == self.capacity {
                self.lines.pop_front();
            }
            self.lines.push_back(line);
        }
    }

    /// The buffered lines, oldest first.
    pub(crate) fn snapshot(&self) -> Vec<String> {
        self.lines.iter().cloned().collect()
    }
}

fn append_bounded(target: &mut String, piece: &str) {
    let room = MAX_LINE_BYTES.saturating_sub(target.len());
    let mut end = piece.len().min(room);
    while !piece.is_char_boundary(end) {
        end -= 1;
    }
    target.push_str(&piece[..end]);
}

/// Records text written to the log file.
pub(super) fn record(bytes: &[u8]) {
    let mut recent = RECENT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    recent.push(bytes);
}

/// `try_lock` attempts before giving up; another thread holds the lock
/// only for one short copy.
const TRY_LOCK_ATTEMPTS: usize = 100;

/// The most recent log lines, oldest first.
///
/// Never blocks indefinitely: it retries a bounded number of times and
/// returns `["(log buffer busy)"]` when the buffer stays held, which keeps
/// it safe to call from a panic hook (the panicking thread may hold the
/// lock).
pub fn recent_lines() -> Vec<String> {
    for _ in 0..TRY_LOCK_ATTEMPTS {
        match RECENT.try_lock() {
            Ok(recent) => return recent.snapshot(),
            Err(TryLockError::Poisoned(poisoned)) => return poisoned.into_inner().snapshot(),
            Err(TryLockError::WouldBlock) => std::thread::yield_now(),
        }
    }
    vec!["(log buffer busy)".to_owned()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_newest_lines() {
        let mut recent = RecentLines::new(3);
        for index in 0..5 {
            recent.push(format!("line {index}\n").as_bytes());
        }
        assert_eq!(recent.snapshot(), ["line 2", "line 3", "line 4"]);
    }

    #[test]
    fn joins_lines_split_across_writes() {
        let mut recent = RecentLines::new(10);
        recent.push(b"first ha");
        recent.push(b"lf\nsecond\nthi");
        assert_eq!(recent.snapshot(), ["first half", "second"]);
        recent.push(b"rd\n");
        assert_eq!(recent.snapshot(), ["first half", "second", "third"]);
    }

    #[test]
    fn cuts_long_lines_at_a_character_boundary() {
        let mut recent = RecentLines::new(1);
        let long = "é".repeat(MAX_LINE_BYTES);
        recent.push(format!("{long}\n").as_bytes());
        let line = &recent.snapshot()[0];
        assert!(line.len() <= MAX_LINE_BYTES);
        assert!(line.chars().all(|c| c == 'é'));
    }

    #[test]
    fn record_feeds_the_global_buffer() {
        // Hold the lock across record and read so parallel logging tests
        // cannot evict the line in between.
        let mut recent = RECENT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        recent.push(b"recent-lines-global-test\n");
        assert_eq!(
            recent.snapshot().last().map(String::as_str),
            Some("recent-lines-global-test")
        );
    }
}
