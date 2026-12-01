//! [`LogView`]: a console over a [`LogRing`], culled like any [`VirtualList`], with follow-tail,
//! selection and copy, a level filter and the theme's monospace font.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use gpui::{
    div, prelude::FluentBuilder as _, px, AnyElement, App, ClipboardItem, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled as _, Window,
};

use super::keys::{CopyLines, SelectAllLines, LOG_CONTEXT};
use super::list::{ItemContext, Layout, VirtualList, VirtualListState};
use super::ring::{cut_line, LevelFilter, LineKind, LogChunk, LogLevel, LogLine, LogRing};
use crate::a11y::{LogA11y, LogRow};
use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crate::theme::styles::{button, text, ButtonSize, ButtonVariant, TextRole};
use crate::theme::{ColorToken, Theme};

/// A log line's height as a multiple of the monospace text size.
const LINE_HEIGHT: f32 = 1.5;

struct LogInner {
    ring: LogRing,
    /// Chunks pushed since the last frame, appended together by the next frame.
    pending: VecDeque<LogChunk>,
    pending_lines: usize,
    pending_bytes: usize,
    following: bool,
    /// Shown lines appended while follow-tail was paused.
    new_while_paused: usize,
    /// Anchor and head of the selection, as sequence numbers.
    selection: Option<(u64, u64)>,
}

/// The lines, follow-tail and selection of one [`LogView`], kept by the view. Cloning shares it.
///
/// Producers call [`LogViewState::push`] as often as output arrives and notify the view; the
/// next frame appends everything pushed since the last one in one go.
#[derive(Clone)]
pub struct LogViewState {
    inner: Rc<RefCell<LogInner>>,
    list: VirtualListState,
}

impl Default for LogViewState {
    fn default() -> Self {
        Self::new(LogRing::default())
    }
}

impl LogViewState {
    /// A view over `ring` (use [`LogRing::new`] for other caps). Starts following the tail.
    pub fn new(ring: LogRing) -> Self {
        let count = ring.shown_len();
        let state = Self {
            inner: Rc::new(RefCell::new(LogInner {
                ring,
                pending: VecDeque::new(),
                pending_lines: 0,
                pending_bytes: 0,
                following: true,
                new_while_paused: 0,
                selection: None,
            })),
            list: VirtualListState::new(Layout::Rows { height: px(20.) }, count),
        };
        if count > 0 {
            state.list.scroll_to_end();
        }
        state
    }

    /// Queues `chunk` for the next frame. Lines are cut to [`super::ring::MAX_LINE_BYTES`] here,
    /// and a backlog bigger than the ring (in lines or bytes) is appended at once, so pending
    /// output never holds more than one ring's worth.
    pub fn push(&self, mut chunk: LogChunk) {
        let (lines, bytes) = match &mut chunk {
            LogChunk::Lines(lines) => {
                let mut bytes = 0;
                for line in lines.iter_mut() {
                    cut_line(line);
                    bytes += LogRing::line_cost(line);
                }
                (lines.len(), bytes)
            }
            _ => (1, LogRing::line_cost("")),
        };
        let over = {
            let mut inner = self.inner.borrow_mut();
            inner.pending_lines += lines;
            inner.pending_bytes += bytes;
            inner.pending.push_back(chunk);
            inner.pending_lines > inner.ring.max_lines()
                || inner.pending_bytes > inner.ring.max_bytes()
        };
        if over {
            self.flush();
        }
    }

    /// Appends everything pushed so far. [`LogView::build`] calls this once per frame.
    pub fn flush(&self) {
        let (evicted, count, following) = {
            let mut inner = self.inner.borrow_mut();
            if inner.pending.is_empty() {
                return;
            }
            inner.pending_lines = 0;
            inner.pending_bytes = 0;
            let (mut evicted, mut shown) = (0, 0);
            while let Some(chunk) = inner.pending.pop_front() {
                let appended = inner.ring.append(chunk);
                evicted += appended.evicted_shown;
                shown += appended.shown;
            }
            if !inner.following {
                inner.new_while_paused += shown;
            }
            (evicted, inner.ring.shown_len(), inner.following)
        };
        self.list.remove_front(evicted);
        self.list.set_count(count);
        if following {
            self.list.scroll_to_end();
        }
    }

    /// Whether new lines scroll into view.
    pub fn is_following(&self) -> bool {
        self.inner.borrow().following
    }

    /// Stops following the tail (scrolling up does this).
    pub fn pause(&self) {
        self.inner.borrow_mut().following = false;
    }

    /// Follows the tail again and scrolls to the newest line ("Jump to latest").
    pub fn jump_to_latest(&self) {
        {
            let mut inner = self.inner.borrow_mut();
            inner.following = true;
            inner.new_while_paused = 0;
        }
        self.list.scroll_to_end();
    }

    /// Shown lines appended while paused.
    pub fn new_while_paused(&self) -> usize {
        self.inner.borrow().new_while_paused
    }

    pub fn filter(&self) -> LevelFilter {
        self.inner.borrow().ring.filter()
    }

    /// Changes the level filter. The cursor stays on its line when that line is still shown.
    pub fn set_filter(&self, filter: LevelFilter) {
        let (cursor, count, following) = {
            let mut inner = self.inner.borrow_mut();
            let seq = self
                .list
                .cursor()
                .and_then(|c| inner.ring.shown(c))
                .map(|line| line.seq);
            inner.ring.set_filter(filter);
            let cursor = seq.and_then(|seq| inner.ring.shown_index(seq));
            (cursor, inner.ring.shown_len(), inner.following)
        };
        self.list.set_count(count);
        self.list.set_cursor(cursor);
        if following {
            self.list.scroll_to_end();
        }
    }

    /// Reads the ring (line count, bytes, shown lines).
    pub fn read<R>(&self, f: impl FnOnce(&LogRing) -> R) -> R {
        f(&self.inner.borrow().ring)
    }

    /// Selects the shown lines from `anchor` to `head` (sequence numbers, either order).
    pub fn select(&self, anchor: u64, head: u64) {
        self.inner.borrow_mut().selection = Some((anchor, head));
    }

    /// Selects every shown line.
    pub fn select_all(&self) {
        let mut inner = self.inner.borrow_mut();
        let len = inner.ring.shown_len();
        let first = inner.ring.shown(0).map(|l| l.seq);
        let last = len
            .checked_sub(1)
            .and_then(|i| inner.ring.shown(i))
            .map(|l| l.seq);
        inner.selection = first.zip(last);
    }

    /// The text of the selected lines that are still kept and shown.
    pub fn selection_text(&self) -> Option<String> {
        let inner = self.inner.borrow();
        let (a, b) = inner.selection?;
        inner.ring.text_of(a.min(b)..=a.max(b))
    }

    /// The text of every shown line.
    pub fn shown_text(&self) -> String {
        self.inner
            .borrow()
            .ring
            .text_of(0..=u64::MAX)
            .unwrap_or_default()
    }

    /// The list under the toolbar (cursor, visible range, scrolling).
    pub fn list(&self) -> &VirtualListState {
        &self.list
    }

    /// Applies a cursor move to the selection and follow-tail: a move to the last line follows
    /// the tail, any other move pauses it.
    fn cursor_moved(&self, index: usize, extend: bool) {
        let mut inner = self.inner.borrow_mut();
        let Some(seq) = inner.ring.shown(index).map(|line| line.seq) else {
            return;
        };
        inner.selection = match (extend, inner.selection) {
            (true, Some((anchor, _))) => Some((anchor, seq)),
            _ => Some((seq, seq)),
        };
        let last = index + 1 == inner.ring.shown_len();
        inner.following = last;
        if last {
            inner.new_while_paused = 0;
        }
    }
}

/// The level filter choices of the toolbar.
const FILTERS: [(&str, LevelFilter); 4] = [
    ("All", LevelFilter::ALL),
    ("Info", LevelFilter::at_least(LogLevel::Info)),
    ("Warnings", LevelFilter::at_least(LogLevel::Warn)),
    ("Errors", LevelFilter::at_least(LogLevel::Error)),
];

/// A log console. Only the lines in view are built; appends from [`LogViewState::push`] land
/// once per frame.
///
/// - **Follow-tail**: new lines scroll into view until the user scrolls up or moves the cursor
///   off the last line. Then a "Jump to latest" button appears, with the count of new lines;
///   scrolling back to the bottom or End follows again.
/// - **Selection**: click a line, Shift+click to extend, arrows to move, Ctrl+A for all. Ctrl+C
///   or the Copy button copies the selection (the button copies every shown line when nothing
///   is selected).
/// - **Level filter**: All, Info, Warnings, Errors. Notices about dropped or unread output always
///   show.
pub struct LogView {
    id: FocusId,
    label: SharedString,
    zone: Zone,
    state: LogViewState,
    on_copy: Option<CopyFn>,
}

/// Receives copied text; see [`LogView::on_copy`].
type CopyFn = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// Hands `text` to `on_copy`, or writes gpui's clipboard when the owner set none.
fn deliver(on_copy: Option<&CopyFn>, text: String, window: &mut Window, cx: &mut App) {
    match on_copy {
        Some(on_copy) => on_copy(text, window, cx),
        None => cx.write_to_clipboard(ClipboardItem::new_string(text)),
    }
}

impl LogView {
    pub fn new(
        id: impl Into<FocusId>,
        label: impl Into<SharedString>,
        state: &LogViewState,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            zone: Zone::Content,
            state: state.clone(),
            on_copy: None,
        }
    }

    /// Receives the copied text (Ctrl+C or the Copy button), so the owner writes it through the
    /// shell's clipboard seam. Without it, the view writes gpui's clipboard itself.
    pub fn on_copy(mut self, f: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_copy = Some(Rc::new(f));
        self
    }

    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    pub fn build(self, focus: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = cx.try_global::<Theme>().cloned().unwrap_or_default();
        let mono = text(&theme, TextRole::Mono);
        let line_height = (mono.size * LINE_HEIGHT).round();
        let state = self.state.clone();
        state.list.set_row_height(line_height);
        // Read the wheel before appending: a flush while following queues a scroll to the end,
        // which would undo a scroll-up made this frame.
        if state.list.take_user_scrolled() {
            if state.list.is_at_end() {
                state.jump_to_latest();
            } else {
                state.pause();
            }
        }
        state.flush();

        let toolbar = self.toolbar(&theme, focus, window, cx);
        let colors = LevelColors::from_theme(&theme);
        let selected_bg = theme.color(ColorToken::AccentSoft);
        let render_state = state.clone();
        let render = move |ctx: ItemContext, _: &mut Window, _: &mut App| {
            let inner = render_state.inner.borrow();
            let Some(line) = inner.ring.shown(ctx.index) else {
                return div().into_any_element();
            };
            let selected = inner
                .selection
                .is_some_and(|(a, b)| (a.min(b)..=a.max(b)).contains(&line.seq));
            mono.apply(div())
                .size_full()
                .px(px(6.))
                .whitespace_nowrap()
                .overflow_hidden()
                .text_color(colors.of(line))
                .when(selected, |el| el.bg(selected_bg))
                .child(line.text.clone())
                .into_any_element()
        };
        let cursor_state = state.clone();
        let lines = VirtualList::new(
            format!("{}.lines", self.id.as_str()),
            self.label.clone(),
            &state.list,
            render,
        )
        .zone(self.zone)
        .on_cursor(move |index, extend, _, _| cursor_state.cursor_moved(index, extend))
        .build(focus, window, cx);

        let copy_state = state.clone();
        let copy_to = self.on_copy.clone();
        let all_state = state.clone();
        div()
            .key_context(LOG_CONTEXT)
            .flex()
            .flex_col()
            .size_full()
            .on_action(
                move |_: &CopyLines, window, cx| match copy_state.selection_text() {
                    Some(text) => deliver(copy_to.as_ref(), text, window, cx),
                    None => cx.propagate(),
                },
            )
            .on_action(move |_: &SelectAllLines, window, _| {
                all_state.select_all();
                window.refresh();
            })
            .child(toolbar)
            .child(
                {
                    // The rows are read when the node is written, after the list's prepaint
                    // has set this frame's visible range.
                    let log_state = state.clone();
                    let label = self.label.clone();
                    LogA11y::apply_deferred(
                        div().id(format!("{}.log", self.id.as_str())),
                        self.label.clone(),
                        move || log_a11y(&log_state, label),
                    )
                }
                .flex_1()
                .min_h_0()
                .child(lines),
            )
            .into_any_element()
    }

    fn toolbar(
        &self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let id = self.id.as_str();
        let current = self.state.filter();
        let mut bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(theme.spacing(6.0))
            .pb(theme.spacing(6.0));
        for (index, (label, filter)) in FILTERS.into_iter().enumerate() {
            let variant = if filter == current {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            };
            let state = self.state.clone();
            bar = bar.child(
                tool_button(theme, variant, label)
                    .id(format!("{id}.filter.{index}"), self.zone)
                    .a11y(A11y::new(Role::Radio, format!("Show {label}")))
                    .on_activate(move |window, _| {
                        state.set_filter(filter);
                        window.refresh();
                    })
                    .build(focus, window, cx),
            );
        }
        let state = self.state.clone();
        let copy_to = self.on_copy.clone();
        bar = bar.child(
            tool_button(theme, ButtonVariant::Ghost, "Copy")
                .id(format!("{id}.copy"), self.zone)
                .on_activate(move |window, cx| {
                    let text = state.selection_text().unwrap_or_else(|| state.shown_text());
                    deliver(copy_to.as_ref(), text, window, cx);
                })
                .build(focus, window, cx),
        );
        if !self.state.is_following() {
            let new = self.state.new_while_paused();
            let label = if new > 0 {
                format!("Jump to latest ({new} new)")
            } else {
                "Jump to latest".to_owned()
            };
            let state = self.state.clone();
            bar = bar.child(
                tool_button(theme, ButtonVariant::Primary, label)
                    .id(format!("{id}.latest"), self.zone)
                    .on_activate(move |window, _| {
                        state.jump_to_latest();
                        window.refresh();
                    })
                    .build(focus, window, cx),
            );
        }
        bar.into_any_element()
    }
}

/// A compact toolbar button, built into a [`Focusable`].
struct ToolButton {
    label: SharedString,
    el: gpui::Div,
    id: Option<(FocusId, Zone)>,
    a11y: Option<A11y>,
    on_activate: Option<Box<dyn Fn(&mut Window, &mut App)>>,
}

fn tool_button(
    theme: &Theme,
    variant: ButtonVariant,
    label: impl Into<SharedString>,
) -> ToolButton {
    let label = label.into();
    let style = button(theme, variant, ButtonSize::Compact);
    let el = style
        .apply(div())
        .flex()
        .items_center()
        .child(label.clone());
    ToolButton {
        label,
        el,
        id: None,
        a11y: None,
        on_activate: None,
    }
}

impl ToolButton {
    fn id(mut self, id: String, zone: Zone) -> Self {
        self.id = Some((id.into(), zone));
        self
    }

    fn a11y(mut self, a11y: A11y) -> Self {
        self.a11y = Some(a11y);
        self
    }

    fn on_activate(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_activate = Some(Box::new(f));
        self
    }

    fn build(self, focus: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let (id, zone) = self.id.expect("tool button id");
        let a11y = self
            .a11y
            .unwrap_or_else(|| A11y::new(Role::Button, self.label.to_string()));
        let mut focusable = Focusable::new(id, zone, a11y, self.el);
        if let Some(f) = self.on_activate {
            focusable = focusable.on_activate(f);
        }
        focusable.build(focus, window, cx)
    }
}

/// Text colours per level.
#[derive(Clone, Copy)]
struct LevelColors {
    error: Hsla,
    warn: Hsla,
    info: Hsla,
    quiet: Hsla,
}

impl LevelColors {
    fn from_theme(theme: &Theme) -> Self {
        Self {
            error: theme.color(ColorToken::Danger),
            warn: theme.color(ColorToken::Warning),
            info: theme.color(ColorToken::Text),
            quiet: theme.color(ColorToken::TextSubtle),
        }
    }

    fn of(&self, line: &LogLine) -> Hsla {
        if line.kind == LineKind::Notice {
            return self.warn;
        }
        match line.level {
            LogLevel::Error => self.error,
            LogLevel::Warn => self.warn,
            LogLevel::Info => self.info,
            LogLevel::Debug | LogLevel::Trace => self.quiet,
        }
    }
}

/// The log's accessible rows: a line per item the list drew this frame (M1-51).
pub(super) fn log_a11y(state: &LogViewState, label: SharedString) -> LogA11y {
    let range = state.list.visible_range();
    state.read(|ring| {
        let rows = range
            .filter_map(|index| {
                ring.shown(index).map(|line| LogRow {
                    key: line.seq,
                    index,
                    text: line.text.clone(),
                })
            })
            .collect();
        LogA11y::new(label, rows, ring.shown_len())
    })
}
