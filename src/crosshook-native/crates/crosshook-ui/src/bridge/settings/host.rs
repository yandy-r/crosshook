//! [`settings_host`]: the Settings page's [`SettingsHost`] over the
//! bootstrapped app. Shell callbacks (`on_section`, `setup_wizard`, `restart`,
//! `on_controller`) start `None`; the shell fills them, like Hero
//! Detail's `open_detail`.

use std::rc::Rc;

use crosshook_core::settings::{HighContrastPreference, ReducedMotionPreference};
use crosshook_view_model::settings::{ContrastChoice, DensityChoice, MotionChoice};
use crosshook_widgets::theme::Density;

use super::{
    diagnostics_host, AppSettings, LauncherEffects, SettingsEffects, SettingsWriter, StorageEffects,
};
use crate::bridge::{external_links, file_dialogs, Session};
use crate::screens::settings::SettingsHost;

/// The production host: effects through [`AppSettings`] with debounced
/// saves, pickers and links through the portal adapters. `on_section`
/// starts `None`; the shell fills it with its history.
pub fn settings_host(session: &Session) -> SettingsHost {
    let writer = SettingsWriter::spawn(session.clone(), session.handle());
    let flush_writer = writer.clone();
    let restart_session = session.clone();
    let appearance_session = session.clone();
    SettingsHost {
        runner: SettingsEffects::runner(AppSettings::new(session.clone()), writer),
        runtime_services: Some(session.clone()),
        dialogs: file_dialogs(session),
        links: external_links(session),
        on_section: None,
        setup_wizard: None,
        restart: Some(Rc::new(move |cx| {
            // Flush the debounce first: a renderer/profiles edit made
            // moments ago must persist before the re-exec (Codex P2).
            let flush = flush_writer.flush();
            let session = restart_session.clone();
            cx.spawn(async move |_cx| {
                flush.await;
                restart_app(&session);
            })
            .detach();
        })),
        on_appearance: Some(Rc::new(
            move |contrast, motion, density, scale, controller, cx| {
                appearance_session.update_live(
                    contrast_to(contrast),
                    motion_to(motion),
                    density_to(density),
                    scale,
                    controller,
                );
                let options = appearance_session.theme_options_live(cx);
                if cx.try_global::<gpui_component::Theme>().is_some() {
                    crate::app::apply_theme(options, cx);
                } else {
                    let theme = crosshook_widgets::theme::Theme::global(cx);
                    crosshook_widgets::theme::Theme::set_global(theme.with_options(options), cx);
                }
                cx.refresh_windows();
            },
        )),
        storage: Some(StorageEffects::runner(session.clone())),
        diagnostics: Some(diagnostics_host(session)),
        launchers: Some(LauncherEffects::runner(session.clone())),
    }
}

fn contrast_to(c: ContrastChoice) -> HighContrastPreference {
    match c {
        ContrastChoice::Auto => HighContrastPreference::Auto,
        ContrastChoice::On => HighContrastPreference::On,
        ContrastChoice::Off => HighContrastPreference::Off,
    }
}

fn motion_to(c: MotionChoice) -> ReducedMotionPreference {
    match c {
        MotionChoice::Auto => ReducedMotionPreference::Auto,
        MotionChoice::Reduced => ReducedMotionPreference::Reduced,
        MotionChoice::Full => ReducedMotionPreference::Full,
    }
}

fn density_to(c: DensityChoice) -> Density {
    match c {
        DensityChoice::Compact => Density::Compact,
        DensityChoice::Comfortable => Density::Comfortable,
        DensityChoice::Spacious => Density::Spacious,
    }
}

/// Restarts the app so a new renderer or profiles directory applies:
/// pending UI settings are written (bounded, as on quit) during the
/// bounded shutdown, then re-exec of this binary with the same
/// arguments and the instance handoff (the fallback relaunch pattern,
/// without a fallback marker). Shutdown and exec run on the Tokio
/// runtime (`shutdown_app` asserts it is off the UI thread), spawned
/// through the session handle like the renderer relaunch.
pub fn restart_app(session: &Session) {
    let app = session.app().clone();
    let plan = session.plan().clone();
    let handle = session.handle().clone();
    let layout_writer = session.layout_writer().clone();
    let pane_writer = session.pane_writer().clone();
    let last_used_profile = session.last_used_profile().clone();
    handle.spawn(async move {
        tokio::join!(
            super::super::ui_flush::flush_ui_writers(
                &layout_writer,
                &pane_writer,
                &last_used_profile
            ),
            super::super::session::shutdown_app(&app)
        );
        drop(app);
        // A restart the user asked for is not a renderer crash (M5-03).
        let _ = tokio::task::spawn_blocking(super::super::renderer_breaker::disarm).await;
        let exe = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(error) => {
                tracing::error!(%error, "restart failed: no executable path");
                std::process::exit(1);
            }
        };
        let mut command = std::process::Command::new(exe);
        command
            .args(std::env::args_os().skip(1))
            .env(crosshook_app::instance_lock::HANDOFF_ENV, "1");
        super::super::renderer_policy::inherited_env_restore(&plan).apply_std(&mut command);
        use std::os::unix::process::CommandExt as _;
        let error = command.exec();
        tracing::error!(%error, "restart failed: exec did not replace the process");
        // The app is already shut down; never linger window-less.
        std::process::exit(1);
    });
}
