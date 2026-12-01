//! Event-driven OS appearance updates. The portal lives on tokio; gpui receives
//! coalesced snapshots through a watch channel and never polls the bus.

use crosshook_core::platform::portals::settings::{
    parse_setting_changed_message, Appearance, PortalContrast, SettingsPortal,
};
use crosshook_widgets::theme::Theme;
use futures_util::StreamExt as _;
use tokio::sync::watch;

use super::{gpui_tokio::Tokio, Session};
use crate::app::apply_theme;

/// Follows the desktop portal after the startup theme has been installed.
/// Explicit `on`/`off` preferences are unaffected by these snapshots.
pub fn follow_system_appearance(session: &Session, cx: &mut gpui::App) {
    let (sender, mut receiver) = watch::channel(Appearance::default());
    Tokio::spawn(cx, async move {
        match SettingsPortal::connect().await {
            Ok(portal) => run_portal(portal, sender).await,
            Err(error) => {
                tracing::debug!(%error, "settings portal unavailable; using normal contrast");
            }
        }
    })
    .detach();

    let ui_session = session.clone();
    cx.spawn(async move |cx| {
        while receiver.changed().await.is_ok() {
            let portal_high_contrast =
                matches!(receiver.borrow_and_update().contrast, PortalContrast::High);
            let options = ui_session.theme_options_with_portal_contrast(portal_high_contrast);
            cx.update(|cx| {
                if Theme::global(cx).options() != &options {
                    apply_theme(options, cx);
                    cx.refresh_windows();
                }
            });
        }
    })
    .detach();
}

async fn run_portal(portal: SettingsPortal, sender: watch::Sender<Appearance>) {
    // Subscribe first so a change racing the initial ReadAll cannot be lost.
    let mut changes = match portal.receive_setting_changed().await {
        Ok(changes) => changes,
        Err(error) => {
            tracing::debug!(%error, "settings portal signal subscription unavailable");
            return;
        }
    };
    let mut appearance = match portal.read_appearance().await {
        Ok(appearance) => appearance,
        Err(error) => {
            tracing::debug!(%error, "settings portal appearance unavailable; using defaults");
            Appearance::default()
        }
    };
    if sender.send(appearance).is_err() {
        return;
    }

    while let Some(message) = changes.next().await {
        match parse_setting_changed_message(&message) {
            Ok(Some(change)) => {
                appearance.apply(change);
                if sender.send(appearance).is_err() {
                    return;
                }
            }
            Ok(None) => {}
            Err(error) => {
                tracing::debug!(%error, "ignoring malformed settings portal change");
            }
        }
    }
    tracing::debug!("settings portal change stream ended");
}
