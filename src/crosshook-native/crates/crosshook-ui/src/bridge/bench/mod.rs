//! Bench-only fixture reads, replay and compositor feedback.

use std::io::{self, BufRead};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crosshook_app::bench;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use super::Session;

pub(crate) mod console_feed;
pub(crate) mod stall_log;

const READY_TAG: u64 = 1;
const MAX_TRIALS: u64 = 1000;

pub(crate) struct Card {
    pub name: String,
    pub cover: Option<PathBuf>,
}

pub(crate) enum Update {
    Library(Vec<Card>),
    Command(Command, u64),
    Line(String),
    ReplayComplete,
    Quit,
}

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Search,
    Favorite,
    Optimization,
    Dpad,
    DpadBack,
    Route,
    Scroll,
}

impl Command {
    fn parse(line: &str) -> Option<Self> {
        Some(match line {
            "search" => Self::Search,
            "toggle_favorite" => Self::Favorite,
            "toggle_optimization" => Self::Optimization,
            "dpad" => Self::Dpad,
            "route_switch" => Self::Route,
            "scroll" => Self::Scroll,
            _ => return None,
        })
    }
}

type Report = extern "C" fn(u64, u64);
type TagFrame = unsafe extern "C" fn(u64, Report);
static PROBE_ORIGIN: OnceLock<Instant> = OnceLock::new();

fn elapsed_ms() -> f64 {
    PROBE_ORIGIN
        .get_or_init(Instant::now)
        .elapsed()
        .as_secs_f64()
        * 1000.0
}

pub(crate) fn hardware_scenario() -> Option<&'static str> {
    if std::env::var("CROSSHOOK_BENCH_HEADLESS").as_deref() == Ok("1") {
        return None;
    }
    bench::active_scenario()
        .map(|scenario| scenario.name)
        .filter(|name| Command::parse(name).is_some())
}

pub(crate) fn hardware_key(scenario: &str, key: &str, odd: bool) -> Option<Command> {
    match (scenario, key, odd) {
        ("search", "q", false) | ("search", "backspace", true) => Some(Command::Search),
        ("dpad", "right", false) => Some(Command::Dpad),
        ("dpad", "left", true) => Some(Command::DpadBack),
        ("toggle_favorite" | "toggle_optimization" | "route_switch", "enter", _) => {
            Command::parse(scenario)
        }
        _ => None,
    }
}

/// A Library scenario that runs against the production shell instead of the stand-in bench view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LibraryScenario {
    /// G5: type into the Library search field.
    Search,
    /// G4: scroll the Library grid.
    Grid,
    /// G4: scroll the Library list.
    List,
    /// Controller D-pad moves between the Library's cards.
    Gamepad,
}

impl LibraryScenario {
    pub(crate) fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "library_search" => Self::Search,
            "library_grid" => Self::Grid,
            "library_list" => Self::List,
            "library_gamepad" => Self::Gamepad,
            _ => return None,
        })
    }

    /// The allowlisted token the app-side markers carry.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Search => "library_search",
            Self::Grid => "library_grid",
            Self::List => "library_list",
            Self::Gamepad => "library_gamepad",
        }
    }
}

/// The production-shell Library scenario selected for this process, if any.
pub(crate) fn library_scenario() -> Option<LibraryScenario> {
    bench::active_scenario().and_then(|scenario| LibraryScenario::parse(scenario.name))
}

/// G4 `health_scroll`: the production shell's Health page, scrolled by the runner.
pub(crate) const HEALTH_SCROLL: &str = "health_scroll";

/// Whether this process runs the native `health_scroll` probe.
pub(crate) fn health_scroll() -> bool {
    bench::active_scenario().is_some_and(|scenario| scenario.name == HEALTH_SCROLL)
}

/// `BENCH_BEGIN` for a scenario whose runner needs only a readiness signal (G4).
pub(crate) fn begin() {
    if let Err(error) = bench::bench_begin() {
        eprintln!("BENCH_ERROR: {error}");
    }
}

/// Clock samples, `BENCH_BEGIN` and the first `armed` mark of an input scenario (G5).
pub(crate) fn arm_input(scenario: &str) {
    if let Err(error) = arm_hardware(scenario) {
        eprintln!("BENCH_ERROR: {error}");
    }
}

pub(crate) fn scenario_mark(scenario: &str, seq: u32, phase: &str) {
    if let Err(error) = bench::bench_mark(scenario, seq, phase, elapsed_ms()) {
        eprintln!("BENCH_ERROR: {error}");
    }
}

fn arm_hardware(scenario: &str) -> Result<(), String> {
    for seq in 0..32 {
        bench::bench_clock(seq, elapsed_ms())?;
    }
    bench::bench_begin()?;
    scenario_mark(scenario, 0, "armed");
    Ok(())
}

static FEEDBACK: OnceLock<UnboundedSender<(u64, u64)>> = OnceLock::new();
/// Set once the READY line was written. The runner reads markers only after READY, so the
/// production-shell probe holds `BENCH_BEGIN` and its marks until then.
static READY_WRITTEN: AtomicBool = AtomicBool::new(false);

/// Whether READY was written (see [`READY_WRITTEN`]).
pub(crate) fn ready_written() -> bool {
    READY_WRITTEN.load(Ordering::Acquire)
}

extern "C" fn presented(tag: u64, ns: u64) {
    if let Some(sender) = FEEDBACK.get() {
        let _ = sender.send((tag, ns));
    }
}

pub(crate) fn monotonic_ns() -> u64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: the writable timespec lives until clock_gettime returns.
    let result = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &raw mut time) };
    assert_eq!(result, 0, "CLOCK_MONOTONIC unavailable");
    u64::try_from(time.tv_sec).expect("nonnegative monotonic seconds") * 1_000_000_000
        + u64::try_from(time.tv_nsec).expect("nonnegative monotonic nanoseconds")
}

/// Pre-READY window-presentation notice (YAN-2052); a no-op outside bench mode and after READY.
/// See `crosshook_app::bench::report_presentation`.
pub(crate) fn report_presentation(presented: bool) {
    if let Err(error) = bench::report_presentation(presented) {
        eprintln!("BENCH_ERROR: {error}");
    }
}

pub(crate) fn enabled() -> bool {
    bench::bench_enabled()
}

pub(crate) struct Presentation(TagFrame);

impl Presentation {
    pub fn tag(&self, tag: u64) {
        // SAFETY: the symbol has the signature declared by wlpresent.c. Its
        // callback only sends integers and remains valid for the process lifetime.
        unsafe { (self.0)(tag, presented) };
    }
}

fn start_common(
    session: &Session,
) -> anyhow::Result<(
    Presentation,
    UnboundedSender<Update>,
    UnboundedReceiver<Update>,
)> {
    // SAFETY: dlsym receives a NUL-terminated static symbol name. The preload
    // stays loaded for the life of the process.
    let symbol = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"crosshook_bench_tag_frame".as_ptr()) };
    anyhow::ensure!(
        !symbol.is_null(),
        "BENCH_ERROR: native bench requires the presentation shim"
    );
    // SAFETY: this is the exact extern C signature exported by the shim.
    let tag = unsafe { std::mem::transmute::<*mut libc::c_void, TagFrame>(symbol) };
    let (updates, receiver) = mpsc::unbounded_channel();
    let (reported, report_rx) = mpsc::unbounded_channel();
    anyhow::ensure!(
        FEEDBACK.set(reported).is_ok(),
        "BENCH_ERROR: benchmark already started"
    );

    session.handle().spawn(report(report_rx, updates.clone()));
    Ok((Presentation(tag), updates, receiver))
}

pub(crate) fn start_idle(session: &Session) -> anyhow::Result<Presentation> {
    let (presentation, _, _) = start_common(session)?;
    Ok(presentation)
}

pub(crate) fn start(
    session: &Session,
) -> anyhow::Result<(Presentation, UnboundedReceiver<Update>)> {
    let (presentation, updates, receiver) = start_common(session)?;
    let profiles = session.app().services().profiles.clone();
    let collections = session.app().services().collections.clone();
    let library = updates.clone();
    let covers = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    session.handle().spawn(async move {
        match profiles
            .list_summaries(move || collections.resolve_defaults_sync(None))
            .await
        {
            Ok(summaries) => {
                let cards = summaries
                    .into_iter()
                    .map(|profile| Card {
                        name: profile.game_name,
                        cover: profile
                            .custom_portrait_art_path
                            .map(PathBuf::from)
                            .or_else(|| {
                                let id = profile.steam_app_id;
                                (!id.is_empty() && id.bytes().all(|c| c.is_ascii_digit()))
                                    .then(|| {
                                        covers.as_ref().map(|root| {
                                            root.join("crosshook/cache/images")
                                                .join(id)
                                                .join("portrait_steam_cdn.jpg")
                                        })
                                    })
                                    .flatten()
                            }),
                    })
                    .collect();
                let _ = library.send(Update::Library(cards));
            }
            Err(error) => {
                eprintln!("BENCH_ERROR: could not load fixture library: {error}");
                let _ = library.send(Update::Quit);
            }
        }
    });
    Ok((presentation, receiver))
}

async fn report(mut reports: UnboundedReceiver<(u64, u64)>, updates: UnboundedSender<Update>) {
    while let Some((tag, ns)) = reports.recv().await {
        if tag == READY_TAG {
            ready(ns, &updates).await;
        } else {
            eprintln!("BENCH_PRESENT {tag} {ns}");
        }
    }
}

async fn ready(ns: u64, updates: &UnboundedSender<Update>) {
    let action = bench::signal_presented_ready(ns);
    READY_WRITTEN.store(true, Ordering::Release);
    match action {
        Ok(bench::ReadyAction::Exit) | Err(_) => {
            let _ = updates.send(Update::Quit);
        }
        Ok(bench::ReadyAction::Replay(plan)) => {
            bench::replay_log(plan, |event| send_line(event, updates)).await;
        }
        Ok(bench::ReadyAction::None) => {
            if let Some(scenario) = deferred_replay_scenario() {
                if let Err(error) = bench::bench_begin() {
                    eprintln!("BENCH_ERROR: {error}");
                    return;
                }
                scenario_mark(scenario, 0, "follow_on");
                let Some(plan) = bench::take_deferred_replay() else {
                    return;
                };
                if scenario == console_feed::CONSOLE_THROUGHPUT {
                    bench::replay_after_go(plan, |event| {
                        line_of(&event).is_some_and(console_feed::send_line)
                    })
                    .await;
                    // The exit follows every line, so the UI tags the paint that drew the last.
                    console_feed::finish();
                } else {
                    bench::replay_after_go(plan, |event| send_line(event, updates)).await;
                    // Queue behind every line so the UI can tag the final console paint.
                    let _ = updates.send(Update::ReplayComplete);
                }
            } else if std::env::var("CROSSHOOK_BENCH_CONTROL").as_deref() == Ok("1") {
                let updates = updates.clone();
                std::thread::spawn(move || read_commands(&updates));
            } else if let Some(scenario) = hardware_scenario() {
                if let Err(error) = arm_hardware(scenario) {
                    eprintln!("BENCH_ERROR: {error}");
                }
            }
        }
    }
}

/// The active scenario whose replay the runner starts with its go line (G8).
fn deferred_replay_scenario() -> Option<&'static str> {
    bench::active_scenario()
        .map(|scenario| scenario.name)
        .filter(|name| matches!(*name, "replay_scroll" | console_feed::CONSOLE_THROUGHPUT))
}

/// The line a replayed `launch-log` event carries.
fn line_of(event: &crosshook_app::ipc::WireEvent) -> Option<String> {
    let payload = serde_json::from_str::<serde_json::Value>(&event.payload).ok()?;
    payload["line"].as_str().map(str::to_owned)
}

fn send_line(event: crosshook_app::ipc::WireEvent, updates: &UnboundedSender<Update>) -> bool {
    line_of(&event).is_some_and(|line| updates.send(Update::Line(line)).is_ok())
}

/// `BENCH_CONSOLE_RING <ns> <lines> <bytes> <appended>`: what the console's ring kept after the
/// replay, and every line it took (kept plus evicted), so the runner can tell no line was lost.
pub(crate) fn console_ring(lines: usize, bytes: usize, appended: u64) {
    eprintln!(
        "BENCH_CONSOLE_RING {} {lines} {bytes} {appended}",
        monotonic_ns()
    );
}

/// The console no longer shows the bench session when its replay ended.
pub(crate) fn console_ring_missing() {
    eprintln!("BENCH_ERROR: the console dropped the bench session");
}

fn read_commands(updates: &UnboundedSender<Update>) {
    for (tag, line) in (2..=MAX_TRIALS + 1).zip(io::stdin().lock().lines()) {
        let Ok(line) = line else { return };
        let Some(command) = Command::parse(&line) else {
            eprintln!("BENCH_ERROR: unknown native benchmark command");
            return;
        };
        let received = monotonic_ns();
        eprintln!("BENCH_INPUT {tag} {received}");
        if updates.send(Update::Command(command, tag)).is_err() {
            return;
        }
    }
}

pub(crate) fn clock_floor() {
    eprintln!("BENCH_CLOCK_FLOOR {} 1", monotonic_ns());
}

pub(crate) fn console_bounds(width: f32, height: f32, bounds: gpui::Bounds<gpui::Pixels>) {
    eprintln!(
        "BENCH_CONSOLE {} {width:.0} {height:.0} {:.0} {:.0} {:.0} {:.0}",
        monotonic_ns(),
        f32::from(bounds.origin.x),
        f32::from(bounds.origin.y),
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
    );
}

/// The injected startup regression (`CROSSHOOK_BENCH_INJECT_STARTUP=1`).
///
/// It must stay far above the performance gate's rejection margin: the
/// gate rejects a startup regression only when the injected median beats
/// the run's own warm median by 10% (at most ~50 ms under the 500 ms warm
/// budget), and the delay is applied on the Library-update path, so up to
/// one software-rendered frame of it is absorbed by the compositor frame
/// pipeline (the 50 ms dose landed as ~32 ms on both fast and slow
/// runners, right at the margin). 200 ms keeps the negative control
/// detectable on every runner without touching the gate thresholds.
pub(crate) const INJECTED_STARTUP_DELAY: Duration = Duration::from_millis(200);

pub(crate) fn startup_delay() -> Duration {
    if std::env::var("CROSSHOOK_BENCH_INJECT_STARTUP").as_deref() == Ok("1") {
        INJECTED_STARTUP_DELAY
    } else {
        Duration::ZERO
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_scenarios_round_trip_and_reject_the_stand_in_ones() {
        for scenario in [
            LibraryScenario::Search,
            LibraryScenario::Grid,
            LibraryScenario::List,
            LibraryScenario::Gamepad,
        ] {
            assert_eq!(LibraryScenario::parse(scenario.name()), Some(scenario));
            assert!(Command::parse(scenario.name()).is_none());
        }
        for name in ["search", "dpad", "replay_scroll", "library", ""] {
            assert_eq!(LibraryScenario::parse(name), None);
        }
    }

    /// The negative control must clear the gate's worst-case margin (10%
    /// of the 500 ms warm budget) even after one frame is absorbed; see
    /// [`INJECTED_STARTUP_DELAY`].
    #[test]
    fn injected_startup_delay_clears_the_gate_margin() {
        assert!(INJECTED_STARTUP_DELAY >= Duration::from_millis(200));
    }
}
