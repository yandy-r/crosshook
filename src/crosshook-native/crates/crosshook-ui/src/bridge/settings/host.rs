//! [`settings_host`]: the Settings page's [`SettingsHost`] over the
//! bootstrapped app. Shell callbacks (`on_section`, `restart`,
//! `on_controller`) start `None`; the shell fills them, like Hero
//! Detail's `open_detail`.

use std::rc::Rc;

use super::{AppSettings, SettingsEffects, SettingsWriter};
use crate::bridge::{external_links, file_dialogs, Session};
use crate::screens::settings::SettingsHost;

/// The production host: effects through [`AppSettings`] with debounced
/// saves, pickers and links through the portal adapters. `on_section`
/// starts `None`; the shell fills it with its history.
pub fn settings_host(session: &Session) -> SettingsHost {
    let writer = SettingsWriter::spawn(session.clone(), session.handle());
    let restart_session = session.clone();
    SettingsHost {
        runner: SettingsEffects::runner(AppSettings::new(session.clone()), writer),
        dialogs: file_dialogs(session),
        links: external_links(session),
        on_section: None,
        restart: Some(Rc::new(move |cx| restart_app(&restart_session, cx))),
        controller_auto_active: session.controller().enabled,
    }
}

/// Restarts the app so a new renderer or profiles directory applies:
/// bounded shutdown on tokio, then re-exec of this binary with the same
/// arguments and the instance handoff (the fallback relaunch pattern,
/// without a fallback marker).
pub fn restart_app(session: &Session, cx: &mut gpui::App) {
    let session = session.clone();
    let plan = session.plan().clone();
    cx.spawn(async move |_| {
        let app = session.app().clone();
        super::super::session::shutdown_app(&app).await;
        drop(app);
        let exe = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(error) => {
                tracing::error!(%error, "restart failed: no executable path");
                return;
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
    })
    .detach();
}
