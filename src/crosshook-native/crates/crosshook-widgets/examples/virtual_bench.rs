//! Bench scenarios for the virtual widgets (M1-18) on a real display:
//!
//! - `log`: replays 50,000 lines at 5,000 lines/s into a [`LogView`] that follows the tail.
//! - `grid`: scrolls a 500-card [`VirtualList`] grid down and back up, 8 px per frame.
//!
//! ```sh
//! cargo run --release --manifest-path src/crosshook-native/Cargo.toml \
//!     -p crosshook-widgets --example virtual_bench -- log   # or: grid
//! ```
//!
//! The window redraws every frame. When the scenario ends it prints one line of `key=value`
//! pairs and quits:
//!
//! - `interval_*`: time between frames (vsync-paced, so jitter shows even when no frame is late);
//! - `work_*`: CPU frame time, from the start of `render` to the end of paint (ms);
//! - for `log`, the ring's bytes and the process RSS growth since the first line (MiB).
//!
//! Compare `work_p95_ms` with the display's refresh interval (5.55 ms at E1's 180.06 Hz).
//! M1-28 folds these scenarios into the bench harness.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crosshook_widgets::focus::{self, FocusLayer};
use crosshook_widgets::r#virtual::{
    self, GridSpec, Layout, LogChunk, LogRing, LogView, LogViewState, VirtualList, VirtualListState,
};
use crosshook_widgets::theme::{fonts, Theme};
use gpui::{
    canvas, div, px, rgb, size, App, AppContext as _, Bounds, Context, IntoElement,
    ParentElement as _, Render, Styled as _, Window, WindowBounds, WindowOptions,
};

const LOG_LINES: usize = 50_000;
const LINES_PER_SECOND: f64 = 5_000.0;
const CARDS: usize = 500;
const SCROLL_STEP: f32 = 8.0;
/// Frames recorded per grid pass (down, then up).
const GRID_FRAMES: usize = 900;

enum Scenario {
    Log {
        state: LogViewState,
        pushed: usize,
        rss_start: Option<u64>,
        done_at: Option<Instant>,
    },
    Grid {
        state: VirtualListState,
        frames: usize,
    },
}

struct Bench {
    focus: FocusLayer,
    scenario: Scenario,
    start: Instant,
    last_frame: Option<Instant>,
    intervals: Vec<Duration>,
    /// CPU time from the start of `render` to the end of paint, per frame.
    work: Rc<RefCell<Vec<Duration>>>,
    finished: bool,
}

impl Bench {
    fn record_frame(&mut self) {
        let now = Instant::now();
        if let Some(last) = self.last_frame.replace(now) {
            self.intervals.push(now - last);
        }
    }

    fn step(&mut self) -> bool {
        match &mut self.scenario {
            Scenario::Log {
                state,
                pushed,
                rss_start,
                done_at,
            } => {
                if rss_start.is_none() {
                    *rss_start = rss_bytes();
                }
                let due = ((self.start.elapsed().as_secs_f64() * LINES_PER_SECOND) as usize)
                    .min(LOG_LINES);
                if due > *pushed {
                    let lines = (*pushed..due)
                        .map(|i| {
                            format!("{i:06}:fixme:d3d:wined3d_check_device_format Unhandled format {i:#x} for device {}", i % 7)
                        })
                        .collect();
                    state.push(LogChunk::Lines(lines));
                    *pushed = due;
                }
                if *pushed == LOG_LINES && done_at.is_none() {
                    *done_at = Some(Instant::now());
                }
                done_at.is_some_and(|t| t.elapsed() > Duration::from_secs(1))
            }
            Scenario::Grid { state, frames } => {
                *frames += 1;
                let delta = if *frames <= GRID_FRAMES / 2 {
                    SCROLL_STEP
                } else {
                    -SCROLL_STEP
                };
                state.scroll_by(px(delta));
                *frames >= GRID_FRAMES
            }
        }
    }

    fn report(&self) {
        let interval = percentiles(&self.intervals);
        let work = percentiles(&self.work.borrow());
        let mut line = format!(
            "frames={} interval_p50_ms={:.2} interval_p95_ms={:.2} interval_p99_ms={:.2} \
             work_p50_ms={:.2} work_p95_ms={:.2} work_p99_ms={:.2} work_max_ms={:.2}",
            self.intervals.len(),
            interval[0],
            interval[1],
            interval[2],
            work[0],
            work[1],
            work[2],
            work[3]
        );
        if let Scenario::Log {
            state, rss_start, ..
        } = &self.scenario
        {
            let mib = |b: u64| b as f64 / (1024.0 * 1024.0);
            let ring = state.read(LogRing::bytes) as u64;
            let growth = rss_bytes()
                .zip(*rss_start)
                .map(|(now, start)| now.saturating_sub(start));
            line.push_str(&format!(
                " lines_kept={} ring_mib={:.2} rss_growth_mib={}",
                state.read(LogRing::len),
                mib(ring),
                growth.map_or("n/a".to_owned(), |g| format!("{:.2}", mib(g)))
            ));
        }
        println!("{line}");
    }
}

/// p50, p95, p99 and max of `samples`, in ms.
fn percentiles(samples: &[Duration]) -> [f64; 4] {
    let mut ms: Vec<f64> = samples.iter().map(|d| d.as_secs_f64() * 1000.0).collect();
    if ms.is_empty() {
        return [0.0; 4];
    }
    ms.sort_by(f64::total_cmp);
    let pct = |p: f64| ms[((ms.len() - 1) as f64 * p).round() as usize];
    [pct(0.50), pct(0.95), pct(0.99), ms[ms.len() - 1]]
}

impl Render for Bench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let started = Instant::now();
        self.focus.begin_frame(window, cx);
        self.record_frame();
        if !self.finished && self.step() {
            self.finished = true;
            self.report();
            cx.defer(|cx| cx.quit());
        }
        window.request_animation_frame();
        let body = match &self.scenario {
            Scenario::Log { state, .. } => {
                LogView::new("bench.log", "Bench log", state).build(&mut self.focus, window, cx)
            }
            Scenario::Grid { state, .. } => {
                VirtualList::new("bench.grid", "Bench cards", state, |ctx, _, _| {
                    div()
                        .size_full()
                        .p(px(8.))
                        .bg(rgb(0x1f2937))
                        .rounded(px(6.))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(div().h(px(150.)).w_full().bg(rgb(0x374151)))
                        .child(format!("Game {}", ctx.index))
                        .into_any_element()
                })
                .build(&mut self.focus, window, cx)
            }
        };
        let work = self.work.clone();
        // Painted last: stamps the end of this frame's CPU work.
        let stamp = canvas(
            |_, _, _| {},
            move |_, _, _, _| work.borrow_mut().push(started.elapsed()),
        )
        .absolute()
        .size_0();
        let root = div()
            .size_full()
            .p(px(12.))
            .bg(rgb(0x111827))
            .text_color(rgb(0xe5e7eb))
            .child(body)
            .child(stamp);
        self.focus.install(root, |b: &mut Bench| &mut b.focus, cx)
    }
}

/// Resident set size of this process, from `/proc/self/statm`.
fn rss_bytes() -> Option<u64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    // 4 KiB pages: the page size on every platform CrossHook ships for.
    Some(pages * 4096)
}

fn main() {
    let which = std::env::args().nth(1).unwrap_or_else(|| "log".to_owned());
    gpui_platform::application().run(move |cx: &mut App| {
        fonts::register(cx).expect("register fonts");
        Theme::set_global(Theme::default(), cx);
        focus::bind_keys(cx);
        r#virtual::bind_keys(cx);
        let scenario = match which.as_str() {
            "grid" => Scenario::Grid {
                state: VirtualListState::new(
                    Layout::Grid(GridSpec {
                        min_cell_width: px(220.),
                        row_height: px(210.),
                        gap: px(12.),
                    }),
                    CARDS,
                ),
                frames: 0,
            },
            _ => Scenario::Log {
                state: LogViewState::default(),
                pushed: 0,
                rss_start: None,
                done_at: None,
            },
        };
        let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|cx| Bench {
                    focus: FocusLayer::new("bench", cx),
                    scenario,
                    start: Instant::now(),
                    last_frame: None,
                    intervals: Vec::new(),
                    work: Rc::default(),
                    finished: false,
                })
            },
        )
        .expect("open window");
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
