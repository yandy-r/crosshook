//! Simulator tests (`#[gpui::test]`): the real shell on a headless window, driven by real
//! keystrokes, mouse events and actions.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crosshook_widgets::focus::{A11y, FocusId, Nav, Role, Zone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, point, px, size, Context, Entity, Modifiers, MouseButton, NavigationDirection,
    ParentElement as _, TestAppContext, VisualTestContext, Window,
};

use super::chrome::{nav_id, BACK_ID, TOGGLE_SIDEBAR_ID};
use super::panels::{INSPECTOR_HANDLE_ID, INSTANCE_WARNING_DISMISS_ID, RESIZE_STEP};
use super::{RegionProbe, Shell, ShellHost, OPEN_CLASSIC_ID};
use crate::bridge::{EffectRunner, LocalFuture};
use crate::platform::dialogs::{
    FileDialogRequest, FileDialogs, PickOutcome, RecentList, TypedPathError,
};
use crate::platform::links::{ExternalLinks, LinkOpenError};
use crate::shell::actions::{self, SkipToContent};
use crate::shell::layout::{LayoutLimits, LayoutPrefs, Rect};
use crate::shell::route::Route;
use crate::shell::HISTORY_CAP;
use crosshook_view_model::file_dialog::TypedPath;
use crosshook_view_model::settings::{PageEffect, PageIntent, SettingsPageModel, SettingsSnapshot};
use crosshook_widgets::overlay::{DismissOverlayBack as GamepadBack, ModalSpec};

const SNAPSHOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/shell_layout.txt"
);
/// The acceptance sizes, and the 1024x800 deck window the Classic smoke suite drew
/// (`console chrome smoke`).
const SIZES: [(f32, f32); 5] = [
    (1280.0, 800.0),
    (1440.0, 900.0),
    (2560.0, 1440.0),
    (3440.0, 1440.0),
    (1024.0, 800.0),
];
pub(super) const DEFAULTS: LayoutPrefs = LayoutPrefs {
    sidebar_collapsed: false,
    inspector_width: 320,
    console_drawer_height: 280,
};
const LIMITS: LayoutLimits = LayoutLimits {
    inspector_width: (240, 640),
    console_drawer_height: (120, 800),
};

/// What the fake host saw.
#[derive(Default)]
pub(super) struct HostLog {
    saved: Vec<LayoutPrefs>,
    pub(super) handoffs: u32,
    /// The handoff result: `Some(message)` fails with it, `None` succeeds.
    fail_with: Option<String>,
}

/// Settings effects for shell tests: Load answers defaults, the rest
/// never answer (no save is driven here).
struct FakeSettingsRunner;

impl EffectRunner<SettingsPageModel> for FakeSettingsRunner {
    fn run(&self, effect: PageEffect) -> LocalFuture<Option<PageIntent>> {
        Box::pin(async move {
            match effect {
                PageEffect::Load => Some(PageIntent::Loaded(SettingsSnapshot::default())),
                _ => None,
            }
        })
    }
}

/// No dialog opens in shell tests.
struct NoDialogs;

impl FileDialogs for NoDialogs {
    fn pick(&self, _: FileDialogRequest, _: &mut gpui::App) -> LocalFuture<PickOutcome> {
        Box::pin(async move { PickOutcome::Cancelled })
    }

    fn resolve_typed(
        &self,
        _: FileDialogRequest,
        _: String,
    ) -> LocalFuture<Result<TypedPath, TypedPathError>> {
        Box::pin(async move { Err(TypedPathError::NotFound) })
    }

    fn remember(&self, _: RecentList, _: Vec<std::path::PathBuf>) {}
}

/// No link opens in shell tests.
struct NoLinks;

impl ExternalLinks for NoLinks {
    fn open(&self, _: String, _: &mut gpui::App) -> LocalFuture<Result<(), LinkOpenError>> {
        Box::pin(async move { Err(LinkOpenError::NotAllowed) })
    }
}

fn fake_settings_host() -> crate::screens::settings::SettingsHost {
    crate::screens::settings::SettingsHost {
        runner: Rc::new(FakeSettingsRunner),
        runtime_services: None,
        dialogs: Rc::new(NoDialogs),
        links: Rc::new(NoLinks),
        on_section: None,
        setup_wizard: None,
        restart: None,
        on_appearance: None,
        storage: None,
        diagnostics: None,
        launchers: None,
    }
}

pub(super) fn host(log: &Rc<RefCell<HostLog>>, prefs: LayoutPrefs) -> ShellHost {
    let saved = log.clone();
    let handoff = log.clone();
    ShellHost {
        prefs,
        limits: LIMITS,
        persist: Rc::new(move |prefs| saved.borrow_mut().saved.push(prefs)),
        open_classic: Rc::new(move |target, cx, on_error| {
            let fail = {
                let mut log = handoff.borrow_mut();
                log.handoffs += 1;
                assert_eq!(target, None, "unported pages open the Library");
                log.fail_with.clone()
            };
            if let Some(message) = fail {
                on_error(message, cx);
            }
        }),
        detail: "test".into(),
        library: None,
        hero: None,
        launch: None,
        settings: Some(fake_settings_host()),
        proton_manager: None,
        community: None,
        health: None,
        compatibility: None,
        discover: None,
        host_tools: None,
        install: None,
        onboarding: None,
        instance_unguarded: false,
        nags: None,
        controller_mode: false,
        collections: None,
        pad_layout: crosshook_widgets::icons::PadLayout::Xbox,
    }
}

pub(super) fn open(
    cx: &mut TestAppContext,
    prefs: LayoutPrefs,
    size: (f32, f32),
) -> (Entity<Shell>, &mut VisualTestContext, Rc<RefCell<HostLog>>) {
    open_with(cx, prefs, size, |_, _, _| {})
}

/// [`open`], with `setup` run on the new shell before its first frame is drawn.
pub(super) fn open_with(
    cx: &mut TestAppContext,
    prefs: LayoutPrefs,
    (w, h): (f32, f32),
    setup: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
) -> (Entity<Shell>, &mut VisualTestContext, Rc<RefCell<HostLog>>) {
    let log = Rc::new(RefCell::new(HostLog::default()));
    cx.update(|cx| {
        Theme::set_global(Theme::default(), cx);
        // Kit inputs (Settings text fields, M3-06) need the Kit theme.
        gpui_kit::init(cx);
        crate::platform::kit_theme::apply(&Theme::default(), cx);
        crosshook_widgets::focus::bind_keys(cx);
        crosshook_widgets::overlay::bind_keys(cx);
        actions::bind_keys(cx);
    });
    let shell_host = host(&log, prefs);
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut shell = Shell::new(shell_host, window, cx);
        setup(&mut shell, window, cx);
        shell
    });
    resize(cx, w, h);
    (view, cx, log)
}

fn resize(cx: &mut VisualTestContext, w: f32, h: f32) {
    cx.simulate_resize(size(px(w), px(h)));
    cx.run_until_parked();
}

pub(super) fn route(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Route {
    view.read_with(cx, |shell, _| shell.route())
}

pub(super) fn focused(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |shell, _| {
        shell
            .focus()
            .zones()
            .focused()
            .map(|id| id.as_str().to_owned())
    })
}

pub(super) fn navigate(view: &Entity<Shell>, cx: &mut VisualTestContext, to: Route) {
    view.update_in(cx, |shell, window, cx| shell.navigate(to, window, cx));
    cx.run_until_parked();
}

pub(super) fn focus(view: &Entity<Shell>, cx: &mut VisualTestContext, id: impl Into<FocusId>) {
    let id = id.into();
    let done = view.update_in(cx, |shell, window, cx| {
        let done = shell.focus.focus(&id, window, cx);
        // A focus move repaints the rings.
        cx.notify();
        done
    });
    assert!(done, "could not focus {id}");
    cx.run_until_parked();
}

/// Moves through the layer, rather than setting focus programmatically, so scroll registration is
/// exercised. Reduced motion makes the assertion independent of a platform frame loop.
fn layer_focus(view: &Entity<Shell>, cx: &mut VisualTestContext, id: impl Into<FocusId>) {
    let id = id.into();
    let done = view.update_in(cx, |shell, window, cx| {
        cx.set_reduce_motion(true);
        let mut done = false;
        for _ in 0..128 {
            if shell.focus.zones().focused() == Some(&id) {
                done = true;
                break;
            }
            if shell.focus.navigate(Nav::Next, window, cx).is_none() {
                break;
            }
        }
        cx.notify();
        done
    });
    assert!(done, "could not layer-focus {id}");
    cx.run_until_parked();
}

#[gpui::test]
fn layout_snapshots_match_at_the_acceptance_sizes(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, SIZES[0]);
    let probe: RegionProbe = RegionProbe::default();
    view.update(cx, |shell, _| shell.set_probe(probe.clone()));
    let mut text = String::new();
    for (w, h) in SIZES {
        resize(cx, w, h);
        let layout = view
            .read_with(cx, |shell, _| shell.layout())
            .expect("laid out");
        let regions = layout.regions((w, h), DEFAULTS, 1.0);
        let measured = probe.borrow();
        writeln!(
            text,
            "## {w}x{h} {} sidebar={:?} console={:?}",
            layout.key.bucket.as_str(),
            layout.sidebar,
            layout.console
        )
        .unwrap();
        for (name, rect) in regions.named() {
            let bounds = measured
                .get(name)
                .unwrap_or_else(|| panic!("{name} not drawn"));
            let drawn = Rect::new(
                f32::from(bounds.origin.x),
                f32::from(bounds.origin.y),
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
            );
            assert!(
                drawn.approx_eq(&rect),
                "{w}x{h} {name}: drawn {drawn}, layout {rect}"
            );
            writeln!(text, "{name} {rect}").unwrap();
        }
        drop(measured);
        probe.borrow_mut().clear();
    }
    if std::env::var_os("UPDATE_SHELL_SNAPSHOTS").is_some() {
        #[allow(clippy::disallowed_methods)]
        std::fs::write(SNAPSHOT, &text).expect("write snapshot"); // allow: ui-layering snapshot test fixture
    }
    #[allow(clippy::disallowed_methods)]
    let expected =
        std::fs::read_to_string(SNAPSHOT) // allow: ui-layering snapshot test fixture
            .expect("missing snapshot; run with UPDATE_SHELL_SNAPSHOTS=1 and review it");
    assert_eq!(
        text, expected,
        "shell layout changed; review and rerun with UPDATE_SHELL_SNAPSHOTS=1"
    );
}

#[gpui::test]
fn a_resize_inside_a_bucket_does_not_relayout(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1500.0, 900.0));
    let relayouts = |cx: &mut VisualTestContext| view.read_with(cx, |shell, _| shell.relayouts());
    let start = relayouts(cx);
    for (w, h) in [(1600.0, 900.0), (2000.0, 1000.0), (1441.0, 821.0)] {
        resize(cx, w, h);
        assert_eq!(relayouts(cx), start, "{w}x{h} is still desk");
    }
    resize(cx, 1300.0, 900.0);
    assert_eq!(relayouts(cx), start + 1, "narrow is a new bucket");
    resize(cx, 1200.0, 950.0);
    assert_eq!(relayouts(cx), start + 1);
}

#[gpui::test]
fn back_and_forward_work_by_keyboard(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    navigate(&view, cx, Route::Health);
    navigate(&view, cx, Route::Settings);
    cx.simulate_keystrokes("alt-left");
    assert_eq!(route(&view, cx), Route::Health);
    cx.simulate_keystrokes("alt-left");
    assert_eq!(route(&view, cx), Route::Library);
    cx.simulate_keystrokes("alt-right alt-right");
    assert_eq!(route(&view, cx), Route::Settings);
}

#[gpui::test]
fn settings_sections_are_history_locations(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    navigate(&view, cx, Route::Settings);
    // Push Appearance as its nav entry does (the shell restore then
    // selects it on the screen).
    view.update_in(cx, |shell, window, cx| {
        shell.navigate_to_settings_section(
            crosshook_view_model::settings::SettingsSection::Appearance,
            window,
            cx,
        );
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |shell, _| shell.can_go_back()));
    cx.simulate_keystrokes("alt-left");
    assert_eq!(route(&view, cx), Route::Settings);
    let section = view.read_with(cx, |shell, cx| {
        shell
            .settings()
            .expect("settings hosted")
            .read(cx)
            .view_model()
            .section()
    });
    assert_eq!(
        section,
        crosshook_view_model::settings::SettingsSection::General
    );
}

#[gpui::test]
fn a_content_settings_link_uses_the_shells_navigation(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    cx.dispatch_action(actions::OpenSettings);
    assert_eq!(route(&view, cx), Route::Settings);
}

#[gpui::test]
fn back_and_forward_work_with_mouse_buttons_4_and_5(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    navigate(&view, cx, Route::Discover);
    let at = point(px(700.0), px(400.0));
    cx.simulate_mouse_down(
        at,
        MouseButton::Navigate(NavigationDirection::Back),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(route(&view, cx), Route::Library);
    cx.simulate_mouse_down(
        at,
        MouseButton::Navigate(NavigationDirection::Forward),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(route(&view, cx), Route::Discover);
}

#[gpui::test]
fn header_and_sidebar_controls_navigate(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    focus(&view, cx, nav_id(Route::HostTools));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(route(&view, cx), Route::HostTools);
    focus(&view, cx, BACK_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(route(&view, cx), Route::Library);
}

#[gpui::test]
fn sidebar_quick_filters_are_focusable_in_full_and_rail(cx: &mut TestAppContext) {
    use super::chrome::{CURRENTLY_PLAYING_ID, FAVORITES_ID};
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    focus(&view, cx, FAVORITES_ID);
    assert_eq!(focused(&view, cx).as_deref(), Some(FAVORITES_ID));
    focus(&view, cx, CURRENTLY_PLAYING_ID);
    assert_eq!(focused(&view, cx).as_deref(), Some(CURRENTLY_PLAYING_ID));
    // Deck width is the icon-only rail: the same ids stay reachable.
    resize(cx, 1000.0, 700.0);
    focus(&view, cx, FAVORITES_ID);
    focus(&view, cx, CURRENTLY_PLAYING_ID);
}

#[gpui::test]
fn gamepad_b_goes_back_only_from_the_content_root(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    navigate(&view, cx, Route::Install);
    focus(&view, cx, OPEN_CLASSIC_ID);

    // B closes an open overlay first; history does not move.
    let modal = view.update(cx, |shell, cx| {
        shell.overlays.open_modal(
            ModalSpec::new("Test dialog"),
            |modal, focus, window, cx| {
                modal
                    .focusable("ok", A11y::new(Role::Button, "OK"), div().child("OK"))
                    .build(focus, window, cx)
            },
            cx,
        )
    });
    assert!(modal.is_some());
    cx.run_until_parked();
    let depth =
        |cx: &mut VisualTestContext| view.read_with(cx, |shell, cx| shell.overlays.depth(cx));
    assert_eq!(depth(cx), 1);
    cx.dispatch_action(GamepadBack);
    cx.run_until_parked();
    assert_eq!(depth(cx), 0);
    assert_eq!(route(&view, cx), Route::Install);

    // In the sidebar, B returns to the content first.
    focus(&view, cx, nav_id(Route::Health));
    cx.dispatch_action(GamepadBack);
    cx.run_until_parked();
    assert_eq!(route(&view, cx), Route::Install);
    assert_eq!(focused(&view, cx).as_deref(), Some(OPEN_CLASSIC_ID));

    // At the content root, B goes back.
    cx.dispatch_action(GamepadBack);
    cx.run_until_parked();
    assert_eq!(route(&view, cx), Route::Library);
}

#[gpui::test]
fn history_is_capped_through_the_shell(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    for n in 0..HISTORY_CAP + 15 {
        navigate(&view, cx, Route::ALL[n % Route::ALL.len()]);
    }
    let back = view.read_with(cx, |shell, _| shell.history().back_len());
    assert_eq!(back, HISTORY_CAP);
}

#[gpui::test]
fn f6_cycles_the_routes_focus_zones(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    let zone =
        |cx: &mut VisualTestContext| view.read_with(cx, |shell, _| shell.focus().zones().zone());
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_eq!(zone(cx), Zone::Sidebar);
    cx.simulate_keystrokes("f6");
    cx.run_until_parked();
    assert_eq!(zone(cx), Zone::Content);
    cx.simulate_keystrokes("f6");
    cx.run_until_parked();
    assert_eq!(zone(cx), Zone::Inspector, "the Library has an inspector");
    cx.dispatch_action(SkipToContent);
    cx.run_until_parked();
    assert_eq!(focused(&view, cx).as_deref(), Some(OPEN_CLASSIC_ID));
}

/// Delivers the window's pending next-frame callbacks and returns how many ran.
pub(super) fn next_frame(cx: &mut VisualTestContext) -> usize {
    let ran = cx.update(gpui::Window::simulate_next_frame);
    cx.run_until_parked();
    ran
}

/// The clock-free guard for M1-19's route-switch budget (the 50 ms itself is timed in
/// `a_route_switch_draws_within_50_ms` and the native benchmark harness, not on shared CI).
///
/// Every switch must be drawn by exactly one frame: the render that draws the new route
/// schedules exactly one next-frame callback (the switch log), so `1` proves that frame
/// happened and nothing else asked for one. The switch must then leave the window idle (no
/// animation or redraw loop), and it rebuilds the shell's layout structure at most once: only
/// when the new route's structure differs (e.g. it has no inspector).
#[gpui::test]
fn a_route_switch_is_drawn_in_one_frame_and_settles(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (2560.0, 1440.0));
    // Warm every route once (first draws register focus handles), then drain the frames.
    for route in Route::ALL {
        navigate(&view, cx, route);
    }
    while next_frame(cx) > 0 {}
    let state = |cx: &mut VisualTestContext| {
        view.read_with(cx, |shell, _| (shell.layout(), shell.relayouts()))
    };

    for to in Route::ALL.into_iter().cycle().skip(1).take(36) {
        let (before, relayouts) = state(cx);
        navigate(&view, cx, to);
        assert_eq!(route(&view, cx), to);
        assert_eq!(next_frame(cx), 1, "switching to {to:?} drew one frame");
        assert_eq!(next_frame(cx), 0, "switching to {to:?} left frames pending");
        let (after, now) = state(cx);
        assert_eq!(
            now - relayouts,
            u64::from(before != after),
            "switching to {to:?} rebuilt the layout more than its structure change needs"
        );
    }
}

/// M1-19's acceptance budget: a route switch takes 50 ms or less on E1.
///
/// Wall-clock, so not part of the default test run: shared CI runners with the software renderer
/// cannot hold a 50 ms bound reliably (it flaked `main`; YAN-2693, GitHub #762). The CI perf gate
/// for this budget belongs to the native benchmark harness (YAN-785). Run it locally, on an
/// otherwise idle machine, with:
///
/// ```text
/// cargo test --manifest-path src/crosshook-native/Cargo.toml -p crosshook-ui --lib \
///     shell::view::tests::a_route_switch_draws_within_50_ms -- --ignored --exact
/// ```
#[gpui::test]
#[ignore = "wall-clock budget; run on reference hardware with --ignored (see doc comment)"]
fn a_route_switch_draws_within_50_ms(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (2560.0, 1440.0));
    // Warm every route once (first draws register focus handles).
    for route in Route::ALL {
        navigate(&view, cx, route);
    }
    let mut worst = Duration::ZERO;
    for route in Route::ALL.into_iter().cycle().take(36) {
        let started = Instant::now();
        navigate(&view, cx, route);
        worst = worst.max(started.elapsed());
    }
    assert!(
        worst <= Duration::from_millis(50),
        "slowest switch took {worst:?}"
    );
}

#[gpui::test]
fn layout_changes_are_persisted(cx: &mut TestAppContext) {
    let (view, cx, log) = open(cx, DEFAULTS, (1440.0, 900.0));
    focus(&view, cx, TOGGLE_SIDEBAR_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let layout = view
        .read_with(cx, |shell, _| shell.layout())
        .expect("laid out");
    assert_eq!(layout.sidebar, crate::shell::SidebarVariant::Rail);
    assert!(log.borrow().saved.last().expect("saved").sidebar_collapsed);

    // Left widens the inspector by one step.
    focus(&view, cx, INSPECTOR_HANDLE_ID);
    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    let saved = *log.borrow().saved.last().expect("saved");
    assert_eq!(i64::from(saved.inspector_width), 320 + RESIZE_STEP);
    assert!(saved.sidebar_collapsed);
}

#[gpui::test]
fn stored_layout_applies_and_out_of_range_values_are_clamped(cx: &mut TestAppContext) {
    let stored = LayoutPrefs {
        sidebar_collapsed: true,
        inspector_width: 9000,
        console_drawer_height: 10,
    };
    let (view, cx, _) = open(cx, stored, (2560.0, 1440.0));
    let prefs = view.read_with(cx, |shell, _| shell.prefs());
    assert_eq!(prefs.inspector_width, LIMITS.inspector_width.1);
    assert_eq!(prefs.console_drawer_height, LIMITS.console_drawer_height.0);
    let layout = view
        .read_with(cx, |shell, _| shell.layout())
        .expect("laid out");
    assert_eq!(layout.sidebar, crate::shell::SidebarVariant::Rail);
}

#[gpui::test]
fn a_failed_classic_handoff_is_shown_and_can_be_retried(cx: &mut TestAppContext) {
    let (view, cx, log) = open(cx, DEFAULTS, (1440.0, 900.0));
    log.borrow_mut().fail_with = Some("The Classic UI could not be started.".into());
    focus(&view, cx, OPEN_CLASSIC_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let error = view.read_with(cx, |shell, _| shell.handoff_error.clone());
    assert_eq!(
        error.as_deref(),
        Some("The Classic UI could not be started.")
    );
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(log.borrow().handoffs, 2);
}

#[gpui::test]
fn skip_to_content_and_gamepad_b_on_a_deck_window(cx: &mut TestAppContext) {
    // Deck width: no inspector and a status bar; no history. A pending handoff (the fake never
    // answers) ignores repeated presses.
    let (view, cx, log) = open(cx, DEFAULTS, (1000.0, 700.0));
    focus(&view, cx, OPEN_CLASSIC_ID);
    cx.simulate_keystrokes("enter enter");
    cx.run_until_parked();
    assert_eq!(log.borrow().handoffs, 1);
    focus(&view, cx, nav_id(Route::Health));
    cx.dispatch_action(SkipToContent);
    cx.run_until_parked();
    assert_eq!(focused(&view, cx).as_deref(), Some(OPEN_CLASSIC_ID));
    cx.dispatch_action(GamepadBack);
    cx.run_until_parked();
    assert_eq!(route(&view, cx), Route::Library);
}

#[gpui::test]
fn resizing_starts_from_the_drawn_width(cx: &mut TestAppContext) {
    let stored = LayoutPrefs {
        inspector_width: 640,
        ..DEFAULTS
    };
    // At 1100 wide only 1100 - 68 - 480 = 552 px fit.
    let (view, cx, log) = open(cx, stored, (1100.0, 900.0));
    focus(&view, cx, INSPECTOR_HANDLE_ID);
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    let saved = *log.borrow().saved.last().expect("saved");
    assert_eq!(i64::from(saved.inspector_width), 552 - RESIZE_STEP);
}

#[gpui::test]
fn dragging_the_inspector_edge_resizes_and_persists_on_release(cx: &mut TestAppContext) {
    let (view, cx, log) = open(cx, DEFAULTS, (1440.0, 900.0));
    // The inspector's left edge: 1440 - 320 = 1120; the strip is 6 px wide.
    let y = px(450.0);
    cx.simulate_mouse_move(point(px(1122.0), y), None, Modifiers::none());
    cx.simulate_mouse_down(point(px(1122.0), y), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(point(px(1062.0), y), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |shell, _| shell.prefs().inspector_width),
        380
    );
    assert!(log.borrow().saved.is_empty(), "nothing persists mid-drag");
    cx.simulate_mouse_up(point(px(1062.0), y), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        log.borrow().saved.last().map(|p| p.inspector_width),
        Some(380)
    );
}

/// The focused control's bounds in the last frame.
fn focused_rect(
    view: &Entity<Shell>,
    cx: &mut VisualTestContext,
) -> crosshook_widgets::focus::Rect {
    view.read_with(cx, |shell, _| shell.focus().focused_rect())
        .expect("a focused control")
}

#[gpui::test]
fn a_short_window_keeps_the_sidebar_footer_and_scrolls_focus_into_view(cx: &mut TestAppContext) {
    // 1440x600 is a desk window: the full sidebar does not fit its height.
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 600.0));
    focus(&view, cx, TOGGLE_SIDEBAR_ID);
    let toggle = focused_rect(&view, cx);
    assert!(
        toggle.y + toggle.height <= 600.0,
        "footer clipped: {toggle:?}"
    );

    layer_focus(&view, cx, nav_id(Route::Compatibility));
    cx.run_until_parked();
    let item = focused_rect(&view, cx);
    // Revealed inside the scroll area, above the fixed footer (Settings, then the toggle).
    assert!(
        item.y >= 0.0 && item.y + item.height <= toggle.y,
        "not revealed: {item:?}"
    );
}

#[gpui::test]
fn a_short_window_scrolls_the_quick_filters_into_view(cx: &mut TestAppContext) {
    use super::chrome::{CURRENTLY_PLAYING_ID, FAVORITES_ID};
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 600.0));
    focus(&view, cx, TOGGLE_SIDEBAR_ID);
    let toggle = focused_rect(&view, cx);
    for id in [FAVORITES_ID, CURRENTLY_PLAYING_ID] {
        layer_focus(&view, cx, id);
        cx.run_until_parked();
        let item = focused_rect(&view, cx);
        assert!(
            item.y >= 0.0 && item.y + item.height <= toggle.y,
            "{id} not revealed above the footer: {item:?}"
        );
    }
}

#[gpui::test]
fn a_fixed_sidebar_footer_does_not_scroll_the_navigation_list(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 600.0));
    layer_focus(&view, cx, nav_id(Route::Library));
    let before = view.read_with(cx, |shell, _| shell.sidebar_scroll.offset());

    view.update_in(cx, |shell, window, cx| {
        shell.focus.navigate(Nav::Last, window, cx);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(focused(&view, cx).as_deref(), Some(TOGGLE_SIDEBAR_ID));
    let after = view.read_with(cx, |shell, _| shell.sidebar_scroll.offset());
    assert_eq!(after, before, "a fixed sibling is not list content");
}

#[gpui::test]
fn an_enlarged_console_scrolls_the_page_to_its_focused_control(cx: &mut TestAppContext) {
    let tall_drawer = LayoutPrefs {
        console_drawer_height: 800,
        ..DEFAULTS
    };
    let (view, cx, _) = open(cx, tall_drawer, (1440.0, 721.0));
    let body = view
        .read_with(cx, |shell, _| shell.layout())
        .expect("laid out")
        .regions((1440.0, 721.0), tall_drawer, 1.0)
        .body;
    focus(&view, cx, nav_id(Route::Health));
    view.update_in(cx, |_, _, cx| cx.set_reduce_motion(true));
    cx.dispatch_action(SkipToContent);
    cx.run_until_parked();
    assert_eq!(focused(&view, cx).as_deref(), Some(OPEN_CLASSIC_ID));
    let button = focused_rect(&view, cx);
    assert!(
        button.y >= body.y && button.y + button.height <= body.y + body.h,
        "button {button:?} outside the body {body}"
    );
}

/// The unguarded-instance warning (YAN-1939): hidden while guarded, shown
/// while unguarded, and its dismiss button hides it for the session.
#[gpui::test]
fn unguarded_instance_warning_shows_and_dismisses(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    assert!(!view.read_with(cx, |shell, _| shell.instance_warning_visible()));

    let log = Rc::new(RefCell::new(HostLog::default()));
    let mut unguarded = host(&log, DEFAULTS);
    unguarded.instance_unguarded = true;
    let (view, cx) = cx.add_window_view(|window, cx| Shell::new(unguarded, window, cx));
    resize(cx, 1440.0, 900.0);
    assert!(view.read_with(cx, |shell, _| shell.instance_warning_visible()));
    focus(&view, cx, INSTANCE_WARNING_DISMISS_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(!view.read_with(cx, |shell, _| shell.instance_warning_visible()));
}

#[gpui::test]
fn route_changes_announce_the_heading_without_moving_focus(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    focus(&view, cx, nav_id(Route::Settings));
    let before = cx.update(|window, cx| window.focused(cx));
    navigate(&view, cx, Route::Settings);
    let spoken = view.read_with(cx, Shell::polite_announcement);
    assert_eq!(spoken.as_deref(), Some("Settings"));
    let after = cx.update(|window, cx| window.focused(cx));
    assert_eq!(after, before);
    assert_eq!(focused(&view, cx).as_deref(), Some("nav.settings"));
}

/// The shell's toasts are spoken through its live regions (M1-51).
#[gpui::test]
fn a_toast_is_announced(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    cx.update(|_, cx| {
        let overlays = view.read(cx).overlays.clone();
        overlays.toast(
            crosshook_widgets::overlay::ToastSpec::success("Profile saved"),
            cx,
        );
    });
    cx.run_until_parked();
    let spoken = cx.update(|_, cx| {
        view.read(cx)
            .announcer
            .current(crosshook_widgets::overlay::Politeness::Polite, cx)
            .map(|message| message.text)
    });
    assert!(
        spoken
            .as_deref()
            .is_some_and(|text| text.contains("Profile saved")),
        "{spoken:?}"
    );
}
