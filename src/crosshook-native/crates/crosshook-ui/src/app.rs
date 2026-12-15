//! gpui event loop: fonts and theme, the main window, and the renderer
//! fallback hook.

use crosshook_widgets::icons::{IconAssets, PadLayout};
use crosshook_widgets::theme::{self, Theme};
use gpui::{px, size, AppContext as _, Bounds, Size, TitlebarOptions, WindowBounds, WindowOptions};

use std::rc::Rc;

use crate::bridge::{self, Session, Started};
use crate::crash::{self, CrashNotice};
use crate::crash_notice;
use crate::platform::{kit_focus, kit_fonts, kit_theme, logging};
use crate::screens::compatibility::CompatibilityHost;
use crate::screens::nag_board::NagBoardHost;
use crate::screens::onboarding::FirstRunFn;
use crate::shell::{self, Shell, ShellHost};

/// gpui's compositor name when no display server is reachable.
const HEADLESS: &str = "headless";
/// Default window size, in logical pixels.
const DEFAULT_WINDOW: Size<f32> = Size {
    width: 1280.0,
    height: 800.0,
};
/// Smallest window size; fits the Steam Deck (1280x800) with room for UI scaling.
pub(crate) const MIN_WINDOW: Size<f32> = Size {
    width: 960.0,
    height: 600.0,
};

/// Builds gpui's platform. Call it before any other thread exists (it edits
/// the environment); `bridge::start` runs it between Phase A and the runtime.
pub fn platform() -> gpui::Application {
    gpui_platform::application().with_assets(IconAssets::new(gpui_kit_assets::Assets))
}

/// Which root view the main window shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RootView {
    #[default]
    App,
    /// The theme gallery (`--gallery`, `gallery` feature).
    #[cfg(feature = "gallery")]
    Gallery,
    /// The profile editor alone, on a new or the named profile
    /// (`--gallery=profile-editor[:<profile>]`, `gallery` feature).
    #[cfg(feature = "gallery")]
    ProfileEditor(Option<String>),
}

/// Runs gpui until the last window closes, then shuts the app down.
///
/// Consumes [`Started`], which only [`bridge::start`] creates, so the event
/// loop cannot start before Phase A and Phase B have completed. `notice` is
/// an earlier crash to report (`bridge::install_crash_reporting`).
pub fn run(
    platform: gpui::Application,
    started: Started,
    root: RootView,
    notice: Option<CrashNotice>,
) {
    bridge::runtime::mark_ui_thread();
    let session = started.session().clone();
    if let Err(error) = crash::egl::run(|| run_event_loop(platform, session, root, notice)) {
        bridge::after_egl_startup_panic(started, error);
    }
    if !started.finish() {
        tracing::warn!("CrossHook exited before every job finished");
    }
}

fn run_event_loop(
    platform: gpui::Application,
    session: Session,
    root: RootView,
    notice: Option<CrashNotice>,
) {
    platform.run(move |cx| {
        bridge::mark_event_loop_begin();
        session.attach(cx);
        bridge::quit_on_termination(cx);
        kit_fonts::start_kit(cx);
        // Before the theme: the Deck fallback reads the primary display's size.
        session.resolve_controller(primary_display_size(cx));
        install_theme(&session, cx);
        bridge::follow_system_appearance(&session, cx);
        // The focus keys plus the GPUI Kit overrides; after `gpui_kit::init`.
        kit_focus::bind_keys(cx);
        crosshook_widgets::overlay::bind_keys(cx);
        crosshook_widgets::form::bind_keys(cx);
        crosshook_widgets::r#virtual::bind_keys(cx);
        crosshook_widgets::split::bind_keys(cx);
        crosshook_widgets::multiline::bind_keys(cx);
        crosshook_widgets::selectable::bind_keys(cx);
        shell::actions::bind_keys(cx);
        crate::screens::library::bind_keys(cx);
        crate::screens::hero::bind_keys(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        // With no Wayland or X11 display gpui starts headless and every
        // window "opens" invisibly; never keep running like that.
        if cx.compositor_name() == HEADLESS {
            bridge::exit_without_display(&session);
            return;
        }
        let result = crash::egl::open(
            session.plan().renderer,
            session.plan().gpu.nvidia_present,
            cx.compositor_name(),
            || open_main_window(&session, root, notice, cx),
        );
        if let Err(error) = result {
            bridge::after_window_failure(&session, &format!("{error:#}"));
        } else {
            // A second launch now raises this window instead of starting
            // beside it; earlier requests stay buffered in the
            // relay until this installs the handler.
            bridge::install_activation(&session, cx);
            // The window is up: clear the renderer crash marker once it has
            // stayed up long enough.
            bridge::arm_health_timer(&session);
            bridge::arm_crash_simulation(&session);
        }
    });
}

/// The primary display's logical size, when gpui knows a display.
fn primary_display_size(cx: &gpui::App) -> Option<(u32, u32)> {
    let size = cx.primary_display()?.bounds().size;
    let dim = |px: gpui::Pixels| f32::from(px).round().max(0.0) as u32;
    Some((dim(size.width), dim(size.height)))
}

/// The CrossHook theme from the startup settings, and GPUI Kit's theme
/// pointed at it.
fn install_theme(session: &Session, cx: &mut gpui::App) {
    apply_theme(session.theme_options(), cx);
}

pub fn apply_theme(options: theme::ThemeOptions, cx: &mut gpui::App) {
    // Live contrast changes keep the current viewport and its breakpoint owner.
    let theme = cx.try_global::<Theme>().map_or_else(
        || Theme::new(options),
        |current| current.with_options(options),
    );
    // gpui's own animations (`with_animation`, GPUI Kit spinners) follow it too.
    cx.set_reduce_motion(theme.options().reduced_motion);
    gpui_component::Theme::change(gpui_component::ThemeMode::Dark, None, cx);
    kit_theme::apply(&theme, cx);
    Theme::set_global(theme, cx);
}

fn open_main_window(
    session: &Session,
    root: RootView,
    notice: Option<CrashNotice>,
    cx: &mut gpui::App,
) -> anyhow::Result<()> {
    let opening = crate::window_size::opening_size(
        session.saved_window_size(),
        cx.primary_display().map(|display| display.bounds().size),
        DEFAULT_WINDOW,
        MIN_WINDOW,
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, opening, cx))),
        window_min_size: Some(size(px(MIN_WINDOW.width), px(MIN_WINDOW.height))),
        app_id: Some(bridge::APP_ID.into()),
        titlebar: Some(TitlebarOptions {
            title: Some("CrossHook".into()),
            ..Default::default()
        }),
        ..WindowOptions::default()
    };
    let plan = session.plan().clone();
    match root {
        RootView::App => {
            // Bench runs open the stand-in bench view, except the idle probe (G3/G7) and the
            // production-shell scenarios, which observe the real shell.
            let library_scenario = bridge::bench::enabled()
                .then(bridge::bench::library_scenario)
                .flatten();
            let health_scroll = bridge::bench::enabled() && bridge::bench::health_scroll();
            let shell_scenario = library_scenario.is_some() || health_scroll;
            let idle_probe = if bridge::bench::enabled() {
                // G6: open the stall log (and write its header) before any window, so before
                // READY; inert unless `CROSSHOOK_BENCH_STALL_LOG` is set.
                bridge::bench::stall_log::arm();
                if !shell_scenario
                    && std::env::var("CROSSHOOK_BENCH_NATIVE_IDLE").as_deref() != Ok("1")
                {
                    return crate::bench::open(options, session, cx);
                }
                if shell_scenario {
                    // Marks carry CLOCK_MONOTONIC microseconds; declare the resolution.
                    bridge::bench::clock_floor();
                }
                Some(bridge::bench::start_idle(session)?)
            } else {
                None
            };
            let host = shell_host(session, cx);
            let software_adapter = Rc::new(std::cell::Cell::new(None));
            let opened_software = Rc::clone(&software_adapter);
            let (_, shell) = gpui_kit::open_window(options, cx, |window, cx| {
                if let Some(presentation) = idle_probe {
                    crate::bench::watch_presentation(window);
                    crate::bench::attach_idle(presentation, window, cx);
                }
                opened_software.set(window.gpu_specs().map(|specs| specs.is_software_emulated));
                let adapter = describe_window(window, &plan);
                let detail = format!("Native preview · renderer {} · {adapter}", plan.renderer);
                let shell = cx.new(|cx| {
                    let mut shell = Shell::new(
                        ShellHost {
                            detail: detail.into(),
                            ..host
                        },
                        window,
                        cx,
                    );
                    shell.start_gamepad(session.controller_choice(), window, cx);
                    crate::window_size::remember(
                        session.prefs_writer().clone(),
                        opening,
                        window,
                        cx,
                    );
                    let writer = session.prefs_writer().clone();
                    shell.configure_palette(session.palette_recent(), move |recent| {
                        writer.save_palette(recent);
                    });
                    shell.start_notifications(session, cx);
                    shell
                });
                if let Some(scenario) = library_scenario {
                    crate::bench::library::attach(&shell, scenario, window, cx);
                }
                if health_scroll {
                    crate::bench::health::attach(&shell, window, cx);
                }
                shell
            })?;
            // Once per login session for the same fallback.
            if let Some(renderer) =
                crate::platform::renderer::renderer_notice(&plan, software_adapter.get())
                    .filter(|notice| plan.notice_shown.as_deref() != Some(notice.key.as_str()))
            {
                bridge::remember_renderer_notice(session, renderer.key.clone());
                shell.update(cx, |shell, cx| shell.show_renderer_notice(renderer, cx));
            }
            if let Some(notice) = notice {
                // Through the shell, which opens it at once and holds the first-run wizard back
                // until it closes (see `shell::view::onboarding`).
                let session = session.clone();
                shell.update(cx, |shell, cx| {
                    shell.show_startup_notice(
                        Box::new(move |overlays, closed, cx| {
                            let opened = crash_notice::open(
                                overlays,
                                notice,
                                move |notice, _| {
                                    bridge::acknowledge_crash(&session, notice.log_path.clone());
                                },
                                move |window, cx| closed(window, cx),
                                cx,
                            );
                            if !opened {
                                tracing::warn!(
                                    "the crash notice could not open; it shows on the next start"
                                );
                            }
                            opened
                        }),
                        cx,
                    );
                });
            }
        }
        #[cfg(feature = "gallery")]
        RootView::Gallery => open_gallery(options, plan, cx)?,
        #[cfg(feature = "gallery")]
        RootView::ProfileEditor(profile) => {
            open_profile_editor(session, profile, options, plan, cx)?;
        }
    }
    Ok(())
}

/// Logs the renderer Phase A selected and the adapter `window` opened with, records the
/// adapter (and the scale factor) for a crash report and the diagnostics export, and returns that adapter description.
fn describe_window(
    window: &gpui::Window,
    plan: &crate::platform::renderer::RendererPlan,
) -> String {
    let adapter = logging::describe_adapter(window.gpu_specs());
    crash::record_adapter(&adapter);
    crash::record_scale_factor(window.scale_factor());
    tracing::info!(renderer = %plan.renderer, %adapter, "window opened");
    if plan.renderer.is_cpu()
        && window
            .gpu_specs()
            .is_some_and(|specs| !specs.is_software_emulated)
    {
        tracing::warn!(
            renderer = %plan.renderer,
            kept_explicit = ?plan.kept_explicit,
            "a CPU renderer was requested, but the window opened on a hardware adapter"
        );
    }
    adapter
}

/// The shell's link to the bridge: the startup layout and its persistence, and every page's
/// host over `session`. Test hosts start from it (`testing::fixture_shell_host`).
pub(crate) fn shell_host(session: &Session, cx: &gpui::App) -> ShellHost {
    let writer = session.prefs_writer().clone();
    // One Community service connection backs Browse and Compatibility.
    let community = Rc::new(bridge::community::AppCommunity::new(session));
    let mut onboarding = bridge::onboarding_host(session, cx);
    onboarding.first_run = first_run_read(onboarding.first_run.take(), bridge::bench::enabled());
    ShellHost {
        prefs: session.layout_prefs(),
        limits: bridge::layout_limits(),
        persist: Rc::new(move |prefs| writer.save_layout(prefs)),
        detail: Default::default(),
        proton_manager: bridge::proton_manager_host(session),
        community: community.clone(),
        compatibility: CompatibilityHost {
            reports: community,
            events: Some(session.clone()),
            proton: Some(bridge::proton_manager_host(session)),
        },
        discover: bridge::discovery_host(session),
        host_tools: crate::screens::host_tools::HostToolsHost {
            port: Rc::new(bridge::host_tools::AppHostTools::new(session)),
            clipboard: Rc::new(crate::platform::clipboard::SystemClipboard),
            links: bridge::external_links(session),
        },
        health: bridge::health_host(session),
        install: bridge::install_host(session, cx),
        onboarding: Some(onboarding),
        instance_unguarded: session.instance_unguarded(),
        nags: NagBoardHost {
            port: Rc::new(bridge::AppNags::new(session)),
            events: Some(session.clone()),
            links: Some(bridge::external_links(session)),
        },
        library: bridge::library_host(session),
        collections: Some(Rc::new(bridge::AppCollections::new(session))),
        hero: Some(crate::screens::hero::HeroHost {
            dll_chooser: Some(Rc::new(bridge::PortalFileChooser::new(session, cx))),
            ..bridge::hero_host(session)
        }),
        launch: Some(bridge::launch_host(session)),
        settings: bridge::settings_host(session),
        controller_mode: session.controller().enabled,
        pad_layout: pad_layout(session.controller()),
    }
}

/// The first-run read the shell gets: none in a bench run, which never opens a first-run modal
/// over what it observes (Add game and Run setup wizard still work).
fn first_run_read(read: Option<FirstRunFn>, bench: bool) -> Option<FirstRunFn> {
    read.filter(|_| !bench)
}

/// Fallback prompt layout before an active device is known.
fn pad_layout(controller: bridge::ControllerSession) -> PadLayout {
    if controller.steam_deck {
        PadLayout::SteamDeck
    } else {
        PadLayout::Xbox
    }
}

/// The theme gallery window.
#[cfg(feature = "gallery")]
fn open_gallery(
    options: WindowOptions,
    plan: crate::platform::renderer::RendererPlan,
    cx: &mut gpui::App,
) -> anyhow::Result<()> {
    gpui_kit::open_window(options, cx, |window, cx| {
        describe_window(window, &plan);
        cx.new(|cx| crosshook_widgets::gallery::ThemeGallery::new(cx))
    })?;
    Ok(())
}

/// The profile editor alone, on a new or the named profile.
#[cfg(feature = "gallery")]
fn open_profile_editor(
    session: &Session,
    profile: Option<String>,
    options: WindowOptions,
    plan: crate::platform::renderer::RendererPlan,
    cx: &mut gpui::App,
) -> anyhow::Result<()> {
    use crate::screens::profiles::workspace::ProfileWorkspaceView;
    use crosshook_view_model::profile::editor::OpenTarget;
    let runner = bridge::ProfileEditorEffects::runner(
        bridge::AppProfileEditor::new(session),
        Rc::new(bridge::PortalFileChooser::new(session, cx)),
    );
    let autosave = bridge::AppProfileAutosave::new(session);
    let changes = bridge::ProfileChanges::subscribe(session);
    let actions = bridge::AppProfileActions::new(session);
    let exchange = bridge::AppProfileExchange::new(session);
    let dialogs = bridge::file_dialogs(session);
    let launchers = bridge::AppLauncherExport::new(session);
    gpui_kit::open_window(options, cx, move |window, cx| {
        describe_window(window, &plan);
        cx.new(|cx| {
            let mut view =
                ProfileWorkspaceView::new(runner, autosave, changes, actions, None, window, cx);
            view.attach_exchange(exchange, dialogs.clone(), cx);
            view.attach_launcher_export(
                Rc::new(launchers),
                Rc::new(crate::platform::clipboard::SystemClipboard),
                dialogs,
                window,
                cx,
            );
            view.guard_window_close(window, cx);
            view.open(profile.map_or(OpenTarget::New, OpenTarget::Existing), cx);
            view
        })
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::future::ready;

    use super::*;

    fn read() -> Option<FirstRunFn> {
        Some(Rc::new(|| Box::pin(ready(true))))
    }

    #[test]
    fn a_bench_run_has_no_first_run_read() {
        assert!(first_run_read(read(), true).is_none());
        assert!(first_run_read(None, true).is_none());
    }

    #[test]
    fn a_normal_run_keeps_the_first_run_read() {
        assert!(first_run_read(read(), false).is_some());
        assert!(first_run_read(None, false).is_none());
    }
}
