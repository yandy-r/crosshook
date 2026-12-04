//! Event-driven OS appearance updates. The portal lives on tokio; gpui receives
//! coalesced snapshots through a watch channel and never polls the bus.

use crosshook_core::platform::portals::settings::{
    parse_setting_changed_message, Appearance, PortalContrast, PortalReducedMotion, SettingsPortal,
};
use crosshook_widgets::theme::Theme;
use futures_util::StreamExt as _;
use tokio::sync::watch;

use super::theme_prefs::PortalAppearance;
use super::{gpui_tokio::Tokio, Session};
use crate::app::apply_theme;

/// Follows the desktop portal after the startup theme has been installed.
/// Explicit contrast and motion preferences are unaffected by these snapshots.
pub fn follow_system_appearance(session: &Session, cx: &mut gpui::App) {
    let (sender, mut receiver) = watch::channel(Appearance::default());
    Tokio::spawn(cx, async move {
        match SettingsPortal::connect().await {
            Ok(portal) => run_portal(portal, sender).await,
            Err(error) => {
                tracing::debug!(%error, "settings portal unavailable; using no OS appearance preference");
            }
        }
    })
    .detach();

    let ui_session = session.clone();
    cx.spawn(async move |cx| {
        while receiver.changed().await.is_ok() {
            let appearance = *receiver.borrow_and_update();
            cx.update(|cx| apply_portal_snapshot(&ui_session, appearance, cx));
        }
    })
    .detach();
}

/// Applies one portal snapshot. It is shared with the session first: Settings edits resolve
/// `auto` against this same latest value. The theme changes only when its options do.
fn apply_portal_snapshot(session: &Session, appearance: Appearance, cx: &mut gpui::App) {
    session.store_portal(portal_appearance(appearance));
    let options = session.theme_options_live(cx);
    if Theme::global(cx).options() != &options {
        apply_theme(options, cx);
        cx.refresh_windows();
    }
}

/// The portal state the theme resolves `auto` preferences against.
fn portal_appearance(appearance: Appearance) -> PortalAppearance {
    PortalAppearance {
        high_contrast: appearance.contrast == PortalContrast::High,
        reduced_motion: appearance.reduced_motion == PortalReducedMotion::Reduced,
    }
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

#[cfg(all(test, feature = "test-support"))]
mod live_theme_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_appearance_maps_each_key() {
        assert_eq!(
            portal_appearance(Appearance::default()),
            PortalAppearance::default()
        );
        assert_eq!(
            portal_appearance(Appearance {
                contrast: PortalContrast::High,
                reduced_motion: PortalReducedMotion::Reduced,
                ..Appearance::default()
            }),
            PortalAppearance {
                high_contrast: true,
                reduced_motion: true,
            }
        );
        assert_eq!(
            portal_appearance(Appearance {
                reduced_motion: PortalReducedMotion::Reduced,
                ..Appearance::default()
            }),
            PortalAppearance {
                high_contrast: false,
                reduced_motion: true,
            }
        );
    }
}
