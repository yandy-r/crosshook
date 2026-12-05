//! The console (Classic `ConsoleDrawer.tsx` / `ConsoleView.tsx`): launch output in the shell's
//! drawer, or one status line when the window is too small or the drawer is collapsed.
//!
//! [`Console`] keeps the [`ConsoleModel`] (sessions, tab, collapse) and one bounded
//! [`LogViewState`] ring per shown session (10,000 lines, 8 MiB). Output is queued with
//! [`LogViewState::push`] as it arrives and appended once per frame when the log view is
//! built, so a flood costs one append and one layout per frame; with no output nothing is
//! notified and nothing redraws. Game and trainer output are separated by session id: each
//! session writes only its own ring, and each ring belongs to one tab.
//!
//! Lines are selectable (click, Shift+click, arrows, Ctrl+A) and copied only on an explicit
//! Ctrl+C or Copy, through the clipboard seam. Nothing here logs line text: launch output can
//! hold paths and secrets.

use std::collections::HashMap;
use std::rc::Rc;

use crosshook_view_model::launch::{
    ConsoleEffect, ConsoleIntent, ConsoleModel, ConsoleTab, StreamStatus,
};
use crosshook_view_model::library::{SessionId, SessionKind};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::{Tab, TabStrip};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::r#virtual::{LogChunk, LogView, LogViewState};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, px, AnyElement, App, Context, Div, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, Styled as _, Window,
};

use crate::bridge::{LogUpdate, SessionUpdate};
use crate::platform::clipboard::Clipboard;

/// Focus id prefix of the console's controls.
pub const CONSOLE_PREFIX: &str = "console";
/// Focus id of the collapse / expand toggle.
pub const TOGGLE_ID: &str = "console.toggle";

/// The row shown when a session's output stops without an exit (the log source failed).
pub const LOST_ROW: &str =
    "Console output stopped: the log source failed. The session keeps running.";

/// Saves the collapsed preference (the bridge coalesces and writes it off the UI thread).
pub type PersistCollapsed = Rc<dyn Fn(bool, &mut App)>;

/// The console's sessions and their rings.
pub struct Console {
    model: ConsoleModel,
    logs: HashMap<SessionId, LogViewState>,
    persist: PersistCollapsed,
    clipboard: Rc<dyn Clipboard>,
    /// The tab the last frame drew as a drawer; `None` when drawn as the status bar.
    visible: Option<ConsoleTab>,
}

impl Console {
    /// A console with the saved collapsed preference.
    pub fn new(collapsed: bool, persist: PersistCollapsed, clipboard: Rc<dyn Clipboard>) -> Self {
        Self {
            model: ConsoleModel::new(collapsed),
            logs: HashMap::new(),
            persist,
            clipboard,
            visible: None,
        }
    }

    /// The model (tests, the shell's status line).
    pub fn model(&self) -> &ConsoleModel {
        &self.model
    }

    /// The ring of session `id`, while the console shows it.
    pub fn log(&self, id: &SessionId) -> Option<&LogViewState> {
        self.logs.get(id)
    }

    /// Number of rings kept.
    pub fn rings(&self) -> usize {
        self.logs.len()
    }

    /// Reduces `intent` and runs its effects.
    pub fn send(&mut self, intent: ConsoleIntent, cx: &mut Context<Self>) {
        for effect in self.model.reduce(intent) {
            match effect {
                ConsoleEffect::Evict(id) => {
                    self.logs.remove(&id);
                }
                ConsoleEffect::PersistCollapsed(collapsed) => (self.persist)(collapsed, cx),
            }
        }
        cx.notify();
    }

    /// Starts showing a launched session's output.
    pub fn attach(
        &mut self,
        id: SessionId,
        kind: SessionKind,
        profile: String,
        cx: &mut Context<Self>,
    ) {
        self.logs.entry(id.clone()).or_default();
        self.send(ConsoleIntent::Attached { id, kind, profile }, cx);
    }

    /// Whether a session of `kind` is still live in its tab.
    pub fn has_live(&self, kind: SessionKind) -> bool {
        self.model
            .session(ConsoleTab::of(kind))
            .is_some_and(|s| s.status == StreamStatus::Live)
    }

    /// Feeds one event of session `id`'s stream. Output of a session the console does not
    /// show is dropped. Output redraws only when its tab is on screen; otherwise it waits in
    /// the ring's bounded queue until the drawer shows it.
    pub fn update(&mut self, id: &SessionId, update: SessionUpdate, cx: &mut Context<Self>) {
        match update {
            SessionUpdate::Log(log) => {
                let Some(ring) = self.logs.get(id) else {
                    return;
                };
                ring.push(chunk(log));
                if self.visible.is_some() && self.visible == self.model.tab_of(id) {
                    cx.notify();
                }
            }
            SessionUpdate::Exited { code, signal } => self.send(
                ConsoleIntent::Exited {
                    id: id.clone(),
                    code,
                    signal,
                },
                cx,
            ),
            // Injection rows are the Trainer tab's (M2-10); diagnostics open their own report.
            SessionUpdate::Injection { .. } | SessionUpdate::Diagnostic { .. } => {}
        }
    }

    /// Session `id`'s stream ended. Without an exit first, an inline error row says so.
    pub fn stream_ended(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let live = self
            .model
            .tab_of(id)
            .and_then(|tab| self.model.session(tab))
            .is_some_and(|s| s.status == StreamStatus::Live);
        if live {
            if let Some(ring) = self.logs.get(id) {
                ring.push(LogChunk::Lines(vec![LOST_ROW.to_owned()]));
            }
        }
        self.send(ConsoleIntent::StreamEnded(id.clone()), cx);
    }
}

fn chunk(log: LogUpdate) -> LogChunk {
    match log {
        LogUpdate::Lines(lines) => LogChunk::Lines(lines),
        LogUpdate::Dropped(n) => LogChunk::Dropped { n },
        LogUpdate::Truncated(bytes) => LogChunk::Truncated { bytes },
    }
}

/// How the shell shows the console.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsoleFrame {
    /// The full drawer.
    Drawer,
    /// One line; `expandable` when the window has room for the drawer (it is collapsed).
    StatusBar {
        /// Whether a "Show" toggle is offered.
        expandable: bool,
    },
}

/// Focus id prefix of the stream tabs; tab `i` is `console.tab.{i}`.
pub const TABS_PREFIX: &str = "console.tab";

/// Builds the console for `frame`, registering its controls with `focus`. `detail` is the
/// shell's renderer line; `handle` the drawer's resize handle.
pub fn build(
    console: &Entity<Console>,
    frame: ConsoleFrame,
    detail: &SharedString,
    handle: Option<Div>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let visible = match frame {
        ConsoleFrame::Drawer => Some(console.read(cx).model.tab()),
        ConsoleFrame::StatusBar { .. } => None,
    };
    if console.read(cx).visible != visible {
        console.update(cx, |c, _| c.visible = visible);
    }
    let status = console.read(cx).model.status_text();
    let shell = div()
        .size_full()
        .relative()
        .bg(theme.color(ColorToken::SurfaceStrong))
        .border_t_1()
        .border_color(theme.color(ColorToken::Border));
    let detail = styles::text(&theme, TextRole::Caption)
        .apply(div())
        .min_w(px(0.0))
        .truncate()
        .child(detail.clone());
    match frame {
        ConsoleFrame::StatusBar { expandable } => {
            let toggle =
                expandable.then(|| toggle_button(console, &theme, false, focus, window, cx));
            shell
                .flex()
                .items_center()
                .gap(theme.spacing(12.0))
                .px(theme.spacing(16.0))
                .child(title(&theme))
                .child(
                    styles::text(&theme, TextRole::Subtle)
                        .apply(div())
                        .min_w(px(0.0))
                        .truncate()
                        .child(status),
                )
                .child(div().flex_1().min_w(theme.spacing(12.0)))
                .children(toggle)
                .child(detail)
                .into_any_element()
        }
        ConsoleFrame::Drawer => {
            let header = header(console, &theme, status, focus, window, cx);
            let body = body(console, &theme, focus, window, cx);
            shell
                .flex()
                .flex_col()
                .gap(theme.spacing(8.0))
                .p(theme.spacing(16.0))
                .child(header)
                .child(div().flex_1().min_h_0().child(body))
                .child(detail)
                .children(handle)
                .into_any_element()
        }
    }
}

fn title(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(styles::icon(
            theme,
            Icon::Terminal,
            IconSize::Sm,
            ColorToken::TextMuted,
        ))
        .child(
            styles::text(theme, TextRole::Eyebrow)
                .apply(div())
                .child("Console"),
        )
}

fn header(
    console: &Entity<Console>,
    theme: &Theme,
    status: String,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let selected = console.read(cx).model.tab();
    let target = console.clone();
    let tabs = TabStrip::new(
        TABS_PREFIX,
        ConsoleTab::ALL
            .iter()
            .map(|&tab| Tab::new(tab, tab.label()))
            .collect(),
        selected,
    )
    .label("Console sessions")
    .zone(Zone::Content)
    .on_select(move |&tab, _, cx| {
        target.update(cx, |c, cx| c.send(ConsoleIntent::SelectTab(tab), cx));
    })
    .build(focus, window, cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.spacing(12.0))
        .child(title(theme))
        .child(tabs)
        .child(
            styles::text(theme, TextRole::Subtle)
                .apply(div())
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .child(status),
        )
        .child(toggle_button(console, theme, true, focus, window, cx))
}

fn toggle_button(
    console: &Entity<Console>,
    theme: &Theme,
    open: bool,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let label = if open { "Hide" } else { "Show" };
    let element = styles::button(theme, ButtonVariant::Ghost, ButtonSize::Compact)
        .apply(div().id("button-face"), true)
        .flex()
        .items_center()
        .child(label);
    let target = console.clone();
    Focusable::new(
        TOGGLE_ID,
        Zone::Content,
        A11y::new(Role::Button, format!("{label} console")),
        element,
    )
    .on_activate(move |_, cx| {
        target.update(cx, |c, cx| c.send(ConsoleIntent::SetCollapsed(open), cx));
    })
    .build(focus, window, cx)
}

fn body(
    console: &Entity<Console>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (tab, ring) = {
        let c = console.read(cx);
        let tab = c.model.tab();
        let ring = c
            .model
            .session(tab)
            .and_then(|session| c.logs.get(&session.id))
            .cloned();
        (tab, ring)
    };
    let Some(ring) = ring else {
        let empty = match tab {
            ConsoleTab::Game => "Launch output appears here.",
            ConsoleTab::Trainer => "Trainer output appears here once a trainer is launched.",
        };
        return styles::text(theme, TextRole::Muted)
            .apply(div())
            .child(empty)
            .into_any_element();
    };
    let source = console.clone();
    LogView::new(
        format!("{CONSOLE_PREFIX}.log.{}", tab.label().to_lowercase()),
        format!("{} output", tab.label()),
        &ring,
    )
    .on_copy(move |text, _, cx| {
        let clipboard = source.read(cx).clipboard.clone();
        clipboard.write_text(&text, cx);
    })
    .build(focus, window, cx)
}

#[cfg(test)]
mod tests;
