//! [`launch_host`]: the shell's launch flows and console over the bootstrapped app.

use std::rc::Rc;

use crate::bridge::{app_events, PaneState, Session};
use crate::platform::clipboard::SystemClipboard;
use crate::screens::launch::flow::{LaunchFlow, LaunchHost};
use crate::shell::ShellLaunchHost;

use super::AppLaunch;

/// The pane id of the console drawer's collapsed state (`[ui.panes.console]`).
pub const CONSOLE_PANE: &str = "console";

/// Classic's `console_drawer_collapsed_default`: the drawer starts collapsed until the user
/// opens it (a launch never does; it only updates the status line).
const CONSOLE_COLLAPSED_DEFAULT: bool = true;

/// The production host: launch and gate calls through [`AppLaunch`], app events through one
/// bus subscription, the console's collapsed state through the pane writer (a failed write
/// keeps the in-memory state), copies through the system clipboard.
pub fn launch_host(session: &Session) -> ShellLaunchHost {
    let port = Rc::new(AppLaunch::new(session));
    let events = session.clone();
    let writer = session.pane_writer().clone();
    let clipboard: Rc<SystemClipboard> = Rc::new(SystemClipboard);
    ShellLaunchHost {
        flow: LaunchHost {
            launch: port.clone(),
            gate: port.clone(),
            prefix_deps: Some(port),
            events: Rc::new(move |cx| {
                app_events(&events, cx, |flow: &mut LaunchFlow, event, cx| {
                    flow.on_ui_event(&event, cx);
                })
            }),
            clipboard: clipboard.clone(),
        },
        console_collapsed: session
            .pane_prefs(CONSOLE_PANE)
            .map_or(CONSOLE_COLLAPSED_DEFAULT, |pane| pane.collapsed),
        // The drawer's height of record is `[ui].console_drawer_height`; the pane entry
        // mirrors the height at the toggle.
        persist_console: Rc::new(move |collapsed, size| {
            writer.save(CONSOLE_PANE, PaneState { size, collapsed });
        }),
        clipboard,
    }
}
