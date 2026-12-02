//! Simulator tests: the console on a headless window, fed like the launch flow feeds it.
//!
//! Covers stream separation by session id, the inline row of a failed log source, the ring
//! bound, and the log-throughput scenario (5,000 lines/s for 10 s, replayed frame by frame).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crosshook_view_model::launch::{ConsoleTab, StreamStatus};
use crosshook_view_model::library::{SessionId, SessionKind};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::r#virtual::LogRing;
use crosshook_widgets::theme::Theme;
use gpui::{
    div, px, size, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, TestAppContext, Window, WindowBounds, WindowHandle, WindowOptions,
};

use super::{build, Console, ConsoleFrame, LOST_ROW};
use crate::bridge::{LogUpdate, SessionUpdate};
use crate::platform::clipboard::MemoryClipboard;

struct Harness {
    focus: FocusLayer,
    console: Entity<Console>,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let console = build(
            &self.console,
            ConsoleFrame::Drawer,
            &SharedString::default(),
            None,
            &mut self.focus,
            window,
            cx,
        );
        let root = div()
            .size_full()
            .child(div().w(px(1200.)).h(px(320.)).child(console));
        self.focus.install(root, |h: &mut Harness| &mut h.focus, cx)
    }
}

type Persisted = Rc<RefCell<Vec<bool>>>;

fn open(cx: &mut TestAppContext) -> (WindowHandle<Harness>, Entity<Console>, Persisted) {
    let persisted: Persisted = Rc::default();
    let sink = persisted.clone();
    let window = cx.update(|cx| {
        Theme::set_global(Theme::default(), cx);
        crosshook_widgets::focus::bind_keys(cx);
        crosshook_widgets::r#virtual::bind_keys(cx);
        let bounds = gpui::Bounds {
            origin: gpui::Point::default(),
            size: size(px(1280.), px(800.)),
        };
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| {
                let console = cx.new(|_| {
                    Console::new(
                        true,
                        Rc::new(move |collapsed, _| sink.borrow_mut().push(collapsed)),
                        Rc::new(MemoryClipboard::default()),
                    )
                });
                cx.new(|cx| {
                    // The shell redraws when the console notifies; so does the harness.
                    cx.observe(&console, |_, _, cx| cx.notify()).detach();
                    Harness {
                        focus: FocusLayer::new("test", cx),
                        console,
                    }
                })
            },
        )
        .expect("window")
    });
    let console = window
        .read_with(cx, |h, _| h.console.clone())
        .expect("harness");
    (window, console, persisted)
}

fn redraw(window: WindowHandle<Harness>, cx: &mut TestAppContext) {
    window.update(cx, |_, _, cx| cx.notify()).unwrap();
    cx.run_until_parked();
}

fn id(raw: &str) -> SessionId {
    SessionId::new(raw)
}

fn lines(prefix: &str, range: std::ops::Range<usize>) -> SessionUpdate {
    SessionUpdate::Log(LogUpdate::Lines(
        range.map(|i| format!("{prefix} line {i}")).collect(),
    ))
}

fn texts(console: &Entity<Console>, session: &str, cx: &mut TestAppContext) -> Vec<String> {
    console.read_with(cx, |c, _| {
        let ring = c.log(&id(session)).expect("ring");
        ring.flush();
        ring.read(|r| {
            (0..r.shown_len())
                .filter_map(|i| r.shown(i))
                .map(|l| l.text.to_string())
                .collect()
        })
    })
}

#[gpui::test]
fn game_and_trainer_output_never_mix(cx: &mut TestAppContext) {
    let (window, console, _) = open(cx);
    console.update(cx, |c, cx| {
        c.attach(id("game-1"), SessionKind::Game, "Quest".into(), cx);
        c.attach(id("trainer-1"), SessionKind::Trainer, "Quest".into(), cx);
    });
    // Interleaved arrival, as two concurrent streams deliver.
    for i in 0..20 {
        console.update(cx, |c, cx| {
            c.update(&id("game-1"), lines("game", i..i + 1), cx);
            c.update(&id("trainer-1"), lines("trainer", i..i + 1), cx);
            // Output of a session the console never attached goes nowhere.
            c.update(&id("other"), lines("other", i..i + 1), cx);
        });
    }
    redraw(window, cx);
    let game = texts(&console, "game-1", cx);
    let trainer = texts(&console, "trainer-1", cx);
    assert_eq!(game.len(), 20);
    assert_eq!(trainer.len(), 20);
    assert!(game.iter().all(|l| l.starts_with("game ")), "{game:?}");
    assert!(
        trainer.iter().all(|l| l.starts_with("trainer ")),
        "{trainer:?}"
    );
    console.read_with(cx, |c, _| {
        assert_eq!(c.rings(), 2);
        assert_eq!(c.model().tab_of(&id("game-1")), Some(ConsoleTab::Game));
        assert_eq!(
            c.model().tab_of(&id("trainer-1")),
            Some(ConsoleTab::Trainer)
        );
        // The console opened collapsed and the harness draws the drawer anyway: output
        // still reaches both rings while the drawer stays collapsed (Classic keeps it
        // collapsed after log output arrives).
        assert!(
            c.model().is_collapsed(),
            "a launch keeps the drawer collapsed"
        );
    });
}

#[gpui::test]
fn a_relaunch_replaces_the_ring_of_its_tab(cx: &mut TestAppContext) {
    let (_, console, _) = open(cx);
    console.update(cx, |c, cx| {
        c.attach(id("game-1"), SessionKind::Game, "Quest".into(), cx);
        c.update(&id("game-1"), lines("old", 0..5), cx);
        c.attach(id("game-2"), SessionKind::Game, "Quest".into(), cx);
    });
    console.read_with(cx, |c, _| {
        assert!(
            c.log(&id("game-1")).is_none(),
            "the older game's ring is dropped"
        );
        assert_eq!(c.rings(), 1);
    });
}

#[gpui::test]
fn a_failed_log_source_shows_an_inline_row_and_keeps_the_session(cx: &mut TestAppContext) {
    let (window, console, _) = open(cx);
    console.update(cx, |c, cx| {
        c.attach(id("game-1"), SessionKind::Game, "Quest".into(), cx);
        c.update(&id("game-1"), lines("game", 0..3), cx);
        c.stream_ended(&id("game-1"), cx);
    });
    redraw(window, cx);
    let shown = texts(&console, "game-1", cx);
    assert_eq!(shown.last().map(String::as_str), Some(LOST_ROW));
    console.read_with(cx, |c, _| {
        assert_eq!(
            c.model().session(ConsoleTab::Game).map(|s| s.status),
            Some(StreamStatus::Lost)
        );
    });

    // A stream that ends after its exit adds no error row.
    console.update(cx, |c, cx| {
        c.attach(id("trainer-1"), SessionKind::Trainer, "Quest".into(), cx);
        c.update(
            &id("trainer-1"),
            SessionUpdate::Exited {
                code: Some(0),
                signal: None,
            },
            cx,
        );
        c.stream_ended(&id("trainer-1"), cx);
    });
    assert!(texts(&console, "trainer-1", cx).is_empty());
}

#[gpui::test]
fn the_toggle_persists_only_the_users_choice(cx: &mut TestAppContext) {
    let (_, console, persisted) = open(cx);
    console.update(cx, |c, cx| {
        c.attach(id("game-1"), SessionKind::Game, "Quest".into(), cx);
    });
    console.read_with(cx, |c, _| {
        assert!(
            c.model().is_collapsed(),
            "a launch leaves the drawer as the user left it"
        );
    });
    assert!(persisted.borrow().is_empty(), "a launch saves nothing");
    // Opening it is the user's choice, and the only thing saved.
    console.update(cx, |c, cx| {
        c.send(
            crosshook_view_model::launch::ConsoleIntent::SetCollapsed(false),
            cx,
        );
    });
    console.read_with(cx, |c, _| assert!(!c.model().is_collapsed()));
    assert_eq!(*persisted.borrow(), [false]);
}

/// Lines per second and seconds of the throughput scenario (YAN-803 acceptance).
const RATE: usize = 5_000;
const SECONDS: usize = 10;
/// Frames per second the replay is cut into (one refresh interval each).
const FPS: usize = 60;
/// A typical Proton log line (~120 bytes).
const LINE: &str = "0024:fixme:d3d:wined3d_check_device_format_conversion Output format \
     WINED3DFMT_B8G8R8X8_UNORM and display format are not supported for conversion.";

/// Replays `RATE` lines/s for `SECONDS` s, one frame's worth per redraw, and returns each
/// frame's update-and-draw time.
fn replay(cx: &mut TestAppContext) -> (Vec<Duration>, usize, usize) {
    let (window, console, _) = open(cx);
    console.update(cx, |c, cx| {
        c.attach(id("game-1"), SessionKind::Game, "Bench".into(), cx);
    });
    redraw(window, cx);
    let per_frame = RATE / FPS;
    let mut frames = Vec::with_capacity(SECONDS * FPS);
    let mut next = 0;
    let mut renders_checked = 0;
    for _ in 0..SECONDS * FPS {
        let batch: Vec<String> = (next..next + per_frame)
            .map(|i| format!("{i:07} {LINE}"))
            .collect();
        next += per_frame;
        let started = Instant::now();
        console.update(cx, |c, cx| {
            c.update(
                &id("game-1"),
                SessionUpdate::Log(LogUpdate::Lines(batch)),
                cx,
            );
        });
        cx.run_until_parked();
        frames.push(started.elapsed());
        renders_checked += 1;
    }
    assert_eq!(renders_checked, SECONDS * FPS);
    let (lines, bytes, end) = console.read_with(cx, |c, _| {
        let ring = c.log(&id("game-1")).expect("ring");
        (
            ring.read(crosshook_widgets::r#virtual::LogRing::len),
            ring.read(crosshook_widgets::r#virtual::LogRing::bytes),
            ring.list().visible_range().end,
        )
    });
    assert_eq!(end, lines, "each frame drew and followed the newest line");
    (frames, lines, bytes)
}

fn p95(frames: &mut [Duration]) -> Duration {
    frames.sort();
    frames[frames.len() * 95 / 100]
}

#[gpui::test]
fn a_log_flood_stays_within_the_ring_bound(cx: &mut TestAppContext) {
    let (mut frames, lines, bytes) = replay(cx);
    let (max_lines, max_bytes) = {
        let ring = LogRing::default();
        (ring.max_lines(), ring.max_bytes())
    };
    assert_eq!(max_lines, 10_000);
    assert!(lines <= max_lines, "{lines} lines kept");
    assert_eq!(lines, max_lines, "the newest 10,000 lines are kept");
    assert!(bytes <= max_bytes, "{bytes} bytes kept");
    assert!(bytes <= 15 * 1024 * 1024);
    let p95 = p95(&mut frames);
    eprintln!(
        "log throughput: {} frames, p95 {:.2} ms, max {:.2} ms, {lines} lines, {:.1} MiB kept",
        frames.len(),
        p95.as_secs_f64() * 1e3,
        frames.last().map_or(0.0, |d| d.as_secs_f64() * 1e3),
        bytes as f64 / (1024.0 * 1024.0)
    );
    // Debug builds draw headless far slower than a release build on a display; the bound
    // here only catches a regression to per-line work. The measured release number is in the
    // PR and the crate README.
    assert!(p95 < Duration::from_millis(250), "p95 {p95:?}");
}
