//! The toolkit-free log model behind [`super::LogView`]: a ring buffer bounded by line count and
//! by bytes, per-line levels, and an incrementally maintained level filter.
//!
//! Every line gets a sequence number that never repeats, so a selection made of sequence numbers
//! stays valid while older lines are evicted. Appending and evicting are O(1) per line; changing
//! the filter rebuilds the filtered index in O(n) over at most [`DEFAULT_MAX_LINES`] lines.

use std::collections::VecDeque;
use std::ops::RangeInclusive;

use gpui::SharedString;

/// Lines kept by default (Classic kept every line; the native console keeps the newest 10k).
pub const DEFAULT_MAX_LINES: usize = 10_000;

/// Bytes of line text kept by default. With [`MAX_LINE_BYTES`] this bounds the ring to a few MiB
/// even when every line is long.
pub const DEFAULT_MAX_BYTES: usize = 8 * 1024 * 1024;

/// Longest line kept, in bytes. A longer line is cut at a character boundary and ends with
/// [`CUT_MARKER`]; the log file on disk keeps it whole.
pub const MAX_LINE_BYTES: usize = 16 * 1024;

/// Appended to a line cut at [`MAX_LINE_BYTES`].
pub const CUT_MARKER: &str = " …";

/// Bookkeeping bytes charged per line on top of its text (the line record and the shared
/// string's header), so a flood of empty lines still counts against the byte budget.
const LINE_OVERHEAD: usize = 64;

/// How far into a line the level is looked for.
const LEVEL_SCAN_BYTES: usize = 96;

/// Cuts `text` to [`MAX_LINE_BYTES`] at a character boundary and appends [`CUT_MARKER`].
/// Returns whether it cut.
pub fn cut_line(text: &mut String) -> bool {
    if text.len() <= MAX_LINE_BYTES {
        return false;
    }
    let mut cut = MAX_LINE_BYTES;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    text.truncate(cut);
    text.push_str(CUT_MARKER);
    // Truncating keeps the original allocation; release it so a queued cut line costs only
    // what it keeps.
    text.shrink_to_fit();
    true
}

/// A line's severity, guessed from its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    /// The level a line's first bytes name: `error`, `err:`, `fatal` or `panic`; `warn`; `debug`
    /// or Wine's `fixme:`; `trace`. Anything else is [`LogLevel::Info`].
    pub fn classify(text: &str) -> LogLevel {
        let mut end = text.len().min(LEVEL_SCAN_BYTES);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let head = text[..end].to_ascii_lowercase();
        let has = |needle: &str| head.contains(needle);
        if has("error") || has("err:") || has("fatal") || has("panic") {
            LogLevel::Error
        } else if has("warn") {
            LogLevel::Warn
        } else if has("debug") || has("fixme:") {
            LogLevel::Debug
        } else if has("trace") {
            LogLevel::Trace
        } else {
            LogLevel::Info
        }
    }
}

/// What a line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// Output from the process.
    Output,
    /// A note from CrossHook about the stream itself (dropped or unread output). Notices pass
    /// every level filter.
    Notice,
}

/// One kept line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    pub seq: u64,
    pub level: LogLevel,
    pub kind: LineKind,
    pub text: SharedString,
}

impl LogLine {
    fn cost(&self) -> usize {
        self.text.len() + LINE_OVERHEAD
    }
}

/// Input for a log view, the widget-side mirror of `crosshook_app::log_tail::LogBatch` (widgets
/// never depend on `crosshook-app`; the `crosshook-ui` bridge maps one to the other).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogChunk {
    /// Complete lines.
    Lines(Vec<String>),
    /// The reader fell behind and `n` earlier batches were dropped.
    Dropped { n: u64 },
    /// About `bytes` of output were left unread at the end; the log file is complete.
    Truncated { bytes: u64 },
}

/// Which lines a view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LevelFilter {
    /// The lowest level shown.
    pub min: Option<LogLevel>,
}

impl LevelFilter {
    /// Shows everything.
    pub const ALL: LevelFilter = LevelFilter { min: None };

    /// Shows `level` and above.
    pub const fn at_least(level: LogLevel) -> Self {
        Self { min: Some(level) }
    }

    pub fn shows(&self, line: &LogLine) -> bool {
        line.kind == LineKind::Notice || self.min.is_none_or(|min| line.level >= min)
    }
}

/// What one append did, for keeping a view's scroll position and selection steady.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Appended {
    /// Lines added that pass the filter.
    pub shown: usize,
    /// Lines evicted from the front that passed the filter.
    pub evicted_shown: usize,
}

/// A bounded log: the newest lines that fit in both the line cap and the byte budget.
#[derive(Debug, Clone)]
pub struct LogRing {
    lines: VecDeque<LogLine>,
    /// Sequence numbers of the kept lines that pass `filter`, ascending.
    shown: VecDeque<u64>,
    filter: LevelFilter,
    next_seq: u64,
    bytes: usize,
    max_lines: usize,
    max_bytes: usize,
    evicted: u64,
}

impl Default for LogRing {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_LINES, DEFAULT_MAX_BYTES)
    }
}

impl LogRing {
    /// A ring keeping at most `max_lines` lines and `max_bytes` bytes (each at least 1).
    pub fn new(max_lines: usize, max_bytes: usize) -> Self {
        Self {
            lines: VecDeque::new(),
            shown: VecDeque::new(),
            filter: LevelFilter::ALL,
            next_seq: 0,
            bytes: 0,
            max_lines: max_lines.max(1),
            max_bytes: max_bytes.max(1),
            evicted: 0,
        }
    }

    /// Kept lines, oldest first.
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Bytes charged against the budget (text plus per-line bookkeeping).
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// The line cap.
    pub fn max_lines(&self) -> usize {
        self.max_lines
    }

    /// The byte budget.
    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Bytes `text` costs against the budget once kept.
    pub fn line_cost(text: &str) -> usize {
        text.len() + LINE_OVERHEAD
    }

    /// Lines evicted since the ring was created.
    pub fn evicted(&self) -> u64 {
        self.evicted
    }

    pub fn filter(&self) -> LevelFilter {
        self.filter
    }

    /// Lines that pass the filter.
    pub fn shown_len(&self) -> usize {
        self.shown.len()
    }

    /// The `index`-th line that passes the filter.
    pub fn shown(&self, index: usize) -> Option<&LogLine> {
        self.shown.get(index).and_then(|seq| self.by_seq(*seq))
    }

    /// The filtered index of the line `seq`, if it is kept and shown.
    pub fn shown_index(&self, seq: u64) -> Option<usize> {
        let (a, b) = self.shown.as_slices();
        match a.binary_search(&seq) {
            Ok(i) => Some(i),
            Err(_) => b.binary_search(&seq).ok().map(|i| a.len() + i),
        }
    }

    /// The kept line `seq`.
    pub fn by_seq(&self, seq: u64) -> Option<&LogLine> {
        let first = self.lines.front()?.seq;
        let index = usize::try_from(seq.checked_sub(first)?).ok()?;
        self.lines.get(index)
    }

    /// Changes the filter and rebuilds the filtered index.
    pub fn set_filter(&mut self, filter: LevelFilter) {
        if filter == self.filter {
            return;
        }
        self.filter = filter;
        self.shown = self
            .lines
            .iter()
            .filter(|line| filter.shows(line))
            .map(|line| line.seq)
            .collect();
    }

    /// Appends `chunk`, evicting from the front to stay within the caps.
    pub fn append(&mut self, chunk: LogChunk) -> Appended {
        let mut appended = Appended::default();
        let first_new = self.next_seq;
        match chunk {
            LogChunk::Lines(lines) => {
                for line in lines {
                    self.push(line, LineKind::Output, first_new, &mut appended);
                }
            }
            LogChunk::Dropped { n } => self.push(
                format!("[crosshook] {n} log updates were dropped because the view fell behind"),
                LineKind::Notice,
                first_new,
                &mut appended,
            ),
            LogChunk::Truncated { bytes } => self.push(
                format!(
                    "[crosshook] about {bytes} bytes of output were not shown; the log file is complete"
                ),
                LineKind::Notice,
                first_new,
                &mut appended,
            ),
        }
        appended
    }

    fn push(&mut self, mut text: String, kind: LineKind, first_new: u64, appended: &mut Appended) {
        cut_line(&mut text);
        let level = match kind {
            LineKind::Output => LogLevel::classify(&text),
            LineKind::Notice => LogLevel::Warn,
        };
        let line = LogLine {
            seq: self.next_seq,
            level,
            kind,
            text: text.into(),
        };
        self.next_seq += 1;
        self.bytes += line.cost();
        if self.filter.shows(&line) {
            self.shown.push_back(line.seq);
            appended.shown += 1;
        }
        self.lines.push_back(line);
        while self.lines.len() > self.max_lines
            || (self.bytes > self.max_bytes && self.lines.len() > 1)
        {
            let Some(old) = self.lines.pop_front() else {
                break;
            };
            self.bytes -= old.cost();
            self.evicted += 1;
            if self.shown.front() == Some(&old.seq) {
                self.shown.pop_front();
                // A line added and evicted by the same append was never seen.
                if old.seq >= first_new {
                    appended.shown -= 1;
                } else {
                    appended.evicted_shown += 1;
                }
            }
        }
    }

    /// The text of the shown lines whose sequence numbers fall in `seqs`, joined by newlines, or
    /// `None` when no shown line falls in it. Blank lines are kept.
    pub fn text_of(&self, seqs: RangeInclusive<u64>) -> Option<String> {
        let mut out: Option<String> = None;
        for seq in self.shown.iter().filter(|seq| seqs.contains(seq)) {
            if let Some(line) = self.by_seq(*seq) {
                match &mut out {
                    Some(text) => {
                        text.push('\n');
                        text.push_str(&line.text);
                    }
                    None => out = Some(line.text.to_string()),
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(range: std::ops::Range<usize>) -> LogChunk {
        LogChunk::Lines(range.map(|i| format!("line {i}")).collect())
    }

    #[test]
    fn levels_come_from_the_start_of_the_line() {
        assert_eq!(LogLevel::classify("ERROR: no prefix"), LogLevel::Error);
        assert_eq!(LogLevel::classify("0024:err:module:load"), LogLevel::Error);
        assert_eq!(LogLevel::classify("[WARN] slow"), LogLevel::Warn);
        assert_eq!(LogLevel::classify("0024:fixme:ntdll"), LogLevel::Debug);
        assert_eq!(LogLevel::classify("TRACE x"), LogLevel::Trace);
        assert_eq!(LogLevel::classify("Launching game"), LogLevel::Info);
        let late = format!("{} error", "x".repeat(LEVEL_SCAN_BYTES));
        assert_eq!(
            LogLevel::classify(&late),
            LogLevel::Info,
            "only the head counts"
        );
        assert_eq!(LogLevel::classify(&"é".repeat(200)), LogLevel::Info);
    }

    #[test]
    fn the_ring_evicts_the_oldest_lines_at_the_line_cap() {
        let mut ring = LogRing::new(10, usize::MAX);
        ring.append(lines(0..25));
        assert_eq!(ring.len(), 10);
        assert_eq!(ring.evicted(), 15);
        assert_eq!(ring.shown(0).unwrap().text.as_ref(), "line 15");
        assert_eq!(ring.shown(9).unwrap().text.as_ref(), "line 24");
        assert!(ring.by_seq(14).is_none(), "evicted lines are gone");
        assert_eq!(ring.by_seq(20).unwrap().text.as_ref(), "line 20");
    }

    #[test]
    fn the_ring_evicts_to_stay_within_the_byte_budget() {
        let mut ring = LogRing::new(usize::MAX, 10 * (LINE_OVERHEAD + 100));
        ring.append(LogChunk::Lines(vec!["x".repeat(100); 25]));
        assert_eq!(ring.len(), 10);
        assert!(ring.bytes() <= 10 * (LINE_OVERHEAD + 100));
    }

    #[test]
    fn long_lines_are_cut_at_a_character_boundary() {
        let mut ring = LogRing::default();
        ring.append(LogChunk::Lines(vec!["é".repeat(MAX_LINE_BYTES)]));
        let text = &ring.shown(0).unwrap().text;
        assert!(text.len() <= MAX_LINE_BYTES + CUT_MARKER.len());
        let mut long = "x".repeat(4 * MAX_LINE_BYTES);
        assert!(cut_line(&mut long));
        assert!(
            long.capacity() <= MAX_LINE_BYTES + CUT_MARKER.len(),
            "the cut releases memory"
        );
        assert!(text.ends_with(CUT_MARKER));
    }

    #[test]
    fn replaying_fifty_thousand_lines_stays_within_budget() {
        let mut ring = LogRing::default();
        for batch in 0..50 {
            // ~120-byte lines, the size of a typical Proton log line.
            let chunk = (0..1000)
                .map(|i| {
                    format!(
                        "{batch:04}:{i:04}:fixme:d3d:wined3d_check_device_format {}",
                        "x".repeat(70)
                    )
                })
                .collect();
            ring.append(LogChunk::Lines(chunk));
        }
        assert_eq!(ring.len(), DEFAULT_MAX_LINES);
        assert_eq!(ring.evicted(), 40_000);
        assert!(
            ring.bytes() < 15 * 1024 * 1024,
            "{} bytes is over the 15 MB budget",
            ring.bytes()
        );
    }

    #[test]
    fn the_filter_tracks_appends_and_evictions() {
        let mut ring = LogRing::new(4, usize::MAX);
        ring.set_filter(LevelFilter::at_least(LogLevel::Warn));
        let appended = ring.append(LogChunk::Lines(vec![
            "info a".into(),
            "warn b".into(),
            "error c".into(),
        ]));
        assert_eq!(
            appended,
            Appended {
                shown: 2,
                evicted_shown: 0
            }
        );
        assert_eq!(ring.shown_len(), 2);
        let appended = ring.append(LogChunk::Lines(vec![
            "info d".into(),
            "info e".into(),
            "info f".into(),
        ]));
        assert_eq!(
            appended,
            Appended {
                shown: 0,
                evicted_shown: 1
            },
            "evicting `warn b` removes a shown line"
        );
        assert_eq!(ring.shown(0).unwrap().text.as_ref(), "error c");
        ring.set_filter(LevelFilter::ALL);
        assert_eq!(ring.shown_len(), 4);
        assert_eq!(ring.shown_index(5), Some(3));
        assert_eq!(ring.shown_index(1), None);
    }

    #[test]
    fn notices_pass_every_filter() {
        let mut ring = LogRing::default();
        ring.set_filter(LevelFilter::at_least(LogLevel::Error));
        ring.append(LogChunk::Dropped { n: 3 });
        ring.append(LogChunk::Truncated { bytes: 4096 });
        assert_eq!(ring.shown_len(), 2);
        assert!(ring
            .shown(0)
            .unwrap()
            .text
            .contains("3 log updates were dropped"));
        assert!(ring.shown(1).unwrap().text.contains("4096 bytes"));
    }

    #[test]
    fn a_line_added_and_evicted_in_one_append_is_not_counted() {
        let mut ring = LogRing::new(3, usize::MAX);
        let appended = ring.append(lines(0..5));
        assert_eq!(
            appended,
            Appended {
                shown: 3,
                evicted_shown: 0
            }
        );
    }

    #[test]
    fn copied_text_covers_shown_lines_in_order() {
        let mut ring = LogRing::default();
        ring.append(LogChunk::Lines(vec![
            "warn a".into(),
            "info b".into(),
            "warn c".into(),
        ]));
        ring.set_filter(LevelFilter::at_least(LogLevel::Warn));
        assert_eq!(ring.text_of(0..=2).as_deref(), Some("warn a\nwarn c"));
        assert_eq!(ring.text_of(5..=9), None);
    }

    #[test]
    fn copied_text_keeps_blank_lines() {
        let mut ring = LogRing::default();
        ring.append(LogChunk::Lines(vec![
            String::new(),
            String::new(),
            "x".into(),
        ]));
        assert_eq!(ring.text_of(0..=2).as_deref(), Some("\n\nx"));
        assert_eq!(
            ring.text_of(0..=0).as_deref(),
            Some(""),
            "a blank line is still a line"
        );
    }
}
