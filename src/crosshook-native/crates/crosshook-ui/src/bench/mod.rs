//! The benchmark-only Library and console on the native renderer, the production console fed
//! through a session feed ([`console`]), and the production-shell Library probe ([`library`]).

mod console;
pub(crate) mod health;
pub(crate) mod library;

use std::time::Duration;
use std::{cell::Cell, rc::Rc};

use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::r#virtual::cursor::Step;
use crosshook_widgets::r#virtual::{
    GridSpec, Layout, LogChunk, LogView, LogViewState, VirtualList, VirtualListState,
};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    canvas, div, img, px, AnyElement, App, AppContext as _, Context, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, Styled as _,
    Window, WindowOptions,
};

use crate::bridge::bench::{self, console_feed, Card, Command, Presentation, Update};
use crate::bridge::Session;
use console::ProductionConsole;

pub(crate) fn open(options: WindowOptions, session: &Session, cx: &mut App) -> anyhow::Result<()> {
    // Before `start`, so the feed exists before READY can start the replay.
    let feed = console_feed::active()
        .then(console_feed::session_feed)
        .transpose()?;
    let (presentation, mut updates) = bench::start(session)?;
    bench::clock_floor();
    let delay = bench::startup_delay();
    let scroll_replay = std::env::var("CROSSHOOK_BENCH_HEADLESS").as_deref() == Ok("1");
    let hardware = bench::hardware_scenario();

    gpui_kit::open_window(options, cx, move |window, cx| {
        watch_presentation(window);
        cx.new(|cx| {
            cx.spawn_in(window, async move |view, cx| {
                let mut batch = Vec::new();
                while updates.recv_many(&mut batch, 512).await > 0 {
                    if batch.iter().any(|update| matches!(update, Update::Quit)) {
                        cx.update(|_, cx| cx.quit()).ok();
                        return;
                    }
                    if !delay.is_zero()
                        && batch
                            .iter()
                            .any(|update| matches!(update, Update::Library(_)))
                    {
                        cx.background_executor().timer(delay).await;
                    }
                    if view
                        .update(cx, |view: &mut BenchView, cx| {
                            let mut changed = false;
                            let mut lines = Vec::new();
                            for update in batch.drain(..) {
                                if let Update::Line(line) = update {
                                    lines.push(line);
                                } else {
                                    view.apply(update);
                                    changed = true;
                                }
                            }
                            if !lines.is_empty() {
                                view.console
                                    .update(cx, |console, cx| console.append(lines, cx));
                            }
                            if changed {
                                cx.notify();
                            }
                        })
                        .is_err()
                    {
                        return;
                    }
                }
            })
            .detach();
            let view = BenchView::new(presentation, scroll_replay, hardware, feed.is_some(), cx);
            if let (Some(feed), Some(production)) = (feed, &view.production) {
                production.follow(feed, window, cx);
            }
            if hardware.is_some() {
                view.hardware_focus.focus(window, cx);
            }
            view
        })
    })?;
    Ok(())
}

/// Report the window's presentation to the bench runner until READY (YAN-2052): the state now,
/// then every change. gpui reports `Hidden` while no frame is presented (on Wayland the
/// xdg-shell v6 `suspended` state: minimized, another virtual desktop), the case where the
/// presented-frame READY never comes. A compositor without that state never reports `Hidden`.
pub(crate) fn watch_presentation(window: &mut Window) {
    bench::report_presentation(window.is_visible());
    window
        .observe_window_visibility(|visibility, _, _| {
            bench::report_presentation(visibility.is_visible());
        })
        .detach();
}

/// Observe the production shell for G3/G7, including its actual subscriptions.
pub(crate) fn attach_idle(presentation: Presentation, window: &mut Window, cx: &App) {
    window.on_next_frame(move |window, _| {
        presentation.tag(1);
        window.refresh();
    });
    if std::env::var("CROSSHOOK_BENCH_INJECT_IDLE").as_deref() == Ok("1") {
        window
            .spawn(cx, async move |cx| loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                if cx.update(|window, _| window.refresh()).is_err() {
                    return;
                }
            })
            .detach();
    }
}

struct BenchView {
    focus: FocusLayer,
    list: VirtualListState,
    console: Entity<Console>,
    /// G8 `console_throughput`: the production console, shown instead of `console`.
    production: Option<ProductionConsole>,
    cards: Rc<Vec<Card>>,
    visible: Rc<Vec<usize>>,
    presentation: Rc<Presentation>,
    tag: u64,
    filter: bool,
    favorite: bool,
    optimization: bool,
    settings: bool,
    hardware: Option<&'static str>,
    hardware_focus: FocusHandle,
    hardware_sequence: u32,
    rendered_sequence: Rc<Cell<u32>>,
    console_geometry: Rc<Cell<Option<(gpui::Size<gpui::Pixels>, gpui::Bounds<gpui::Pixels>)>>>,
}

impl BenchView {
    fn new(
        presentation: Presentation,
        scroll_replay: bool,
        hardware: Option<&'static str>,
        production: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus: FocusLayer::new("bench", cx),
            list: VirtualListState::new(
                Layout::Grid(GridSpec {
                    min_cell_width: px(166.),
                    row_height: px(197.),
                    gap: px(10.),
                }),
                0,
            ),
            console: cx.new(|cx| Console::new(scroll_replay, cx)),
            production: production.then(|| ProductionConsole::new(cx)),
            cards: Rc::default(),
            visible: Rc::default(),
            presentation: Rc::new(presentation),
            tag: 0,
            filter: false,
            favorite: false,
            optimization: false,
            settings: false,
            hardware,
            hardware_focus: cx.focus_handle(),
            hardware_sequence: 0,
            rendered_sequence: Rc::default(),
            console_geometry: Rc::default(),
        }
    }

    fn apply(&mut self, update: Update) {
        match update {
            Update::Library(cards) => {
                self.cards = Rc::new(cards);
                self.refilter();
                self.tag = 1;
            }
            Update::Line(_) | Update::Quit => {}
            Update::ReplayComplete => self.tag = 2,
            Update::Command(command, tag) => {
                self.interact(command);
                self.tag = tag;
            }
        }
    }

    fn refilter(&mut self) {
        self.visible = Rc::new(
            self.cards
                .iter()
                .enumerate()
                .filter_map(|(index, card)| {
                    (!self.filter || card.name.to_ascii_lowercase().contains('q')).then_some(index)
                })
                .collect(),
        );
        self.list.set_count(self.visible.len());
    }

    fn interact(&mut self, command: Command) {
        match command {
            Command::Search => {
                self.filter = !self.filter;
                self.refilter();
            }
            Command::Favorite => self.favorite = !self.favorite,
            Command::Optimization => self.optimization = !self.optimization,
            Command::Dpad => {
                if self.list.move_cursor(Step::Next).is_none() {
                    self.list.set_cursor(Some(0));
                }
            }
            Command::DpadBack => {
                self.list.move_cursor(Step::Prev);
            }
            Command::Route => self.settings = !self.settings,
            Command::Scroll => self.list.scroll_by(px(36.)),
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(scenario) = self.hardware.filter(|_| self.tag != 0 && !event.is_held) else {
            return;
        };
        let odd = !self.hardware_sequence.is_multiple_of(2);
        if let Some(command) = bench::hardware_key(scenario, &event.keystroke.key, odd) {
            self.interact(command);
            self.hardware_sequence += 1;
            cx.notify();
        }
    }

    fn library(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.settings {
            return div().child("Settings").into_any_element();
        }
        if self.cards.is_empty() {
            return div()
                .child(if self.tag == 0 {
                    "Loading Library"
                } else {
                    "Library is empty"
                })
                .into_any_element();
        }
        let cards = self.cards.clone();
        let visible = self.visible.clone();
        VirtualList::new("bench-library", "Library", &self.list, move |item, _, _| {
            let card = &cards[visible[item.index]];
            let cover = card
                .cover
                .clone()
                .map(|path| img(path).w_full().h(px(164.)));
            div()
                .size_full()
                .p(px(4.))
                .children(cover)
                .child(card.name.clone())
                .into_any_element()
        })
        .build(&mut self.focus, window, cx)
    }
}

impl Render for BenchView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::global(cx);
        let surface = theme.color(ColorToken::SurfaceStrong);
        let text = theme.color(ColorToken::Text);
        self.focus.begin_frame(window, cx);
        let library = self.library(window, cx);
        let (console, console_h) = match &self.production {
            Some(production) => (production.build(&mut self.focus, window, cx), px(320.)),
            None => (self.console.clone().into_any_element(), px(220.)),
        };
        let presentation = self.presentation.clone();
        let tag = self.tag;
        let hardware = self.hardware;
        let sequence = self.hardware_sequence;
        let rendered = self.rendered_sequence.clone();
        let marker = canvas(
            |_, _, _| {},
            move |_, _, _, _| {
                if tag != 0 {
                    presentation.tag(tag);
                }
                if let Some(scenario) = hardware.filter(|_| sequence > rendered.replace(sequence)) {
                    bench::scenario_mark(scenario, sequence - 1, "render");
                    bench::scenario_mark(scenario, sequence, "armed");
                }
            },
        )
        .absolute()
        .size_0();

        let dimensions = window.viewport_size();
        let last_console = self.console_geometry.clone();
        let geometry = canvas(
            |_, _, _| {},
            move |bounds, _, _, _| {
                if last_console.replace(Some((dimensions, bounds))) != Some((dimensions, bounds)) {
                    bench::console_bounds(
                        dimensions.width.into(),
                        dimensions.height.into(),
                        bounds,
                    );
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let body = div()
            .track_focus(&self.hardware_focus)
            .on_key_down(cx.listener(Self::key_down))
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(16.))
            .bg(surface)
            .text_color(text)
            .child(if self.settings { "Settings" } else { "Library" })
            .child(format!(
                "Search: {} · Favorite: {} · Optimization: {}",
                if self.filter { "q" } else { "" },
                self.favorite,
                self.optimization
            ))
            .child(div().min_h(px(0.)).flex_1().child(library))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .h(console_h)
                    .child(console)
                    .child(geometry),
            )
            .child(marker);
        self.focus
            .install(body, |view: &mut Self| &mut view.focus, cx)
    }
}

// Replay invalidates the log entity without rebuilding the library grid on each batch.
struct Console {
    focus: FocusLayer,
    log: LogViewState,
    scroll_replay: bool,
}

impl Console {
    fn new(scroll_replay: bool, cx: &mut Context<Self>) -> Self {
        Self {
            focus: FocusLayer::new("bench-console", cx),
            log: LogViewState::default(),
            scroll_replay,
        }
    }

    fn append(&mut self, lines: Vec<String>, cx: &mut Context<Self>) {
        self.log.push(LogChunk::Lines(lines));
        if self.scroll_replay {
            if self.log.is_following() {
                self.log.pause();
            }
            self.log.list().scroll_by(px(24.));
        }
        cx.notify();
    }
}

impl Render for Console {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let log =
            LogView::new("bench-console", "Console", &self.log).build(&mut self.focus, window, cx);
        self.focus.install(
            div().size_full().child(log),
            |console: &mut Self| &mut console.focus,
            cx,
        )
    }
}
