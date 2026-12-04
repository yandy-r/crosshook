//! How the OS appearance and the Settings choices reach the live theme (YAN-797): the native
//! replacement for Classic's `useHighContrastTheme` / `useMotionAttributeSync` tests. The
//! portal itself (D-Bus) is not driven; its snapshots are fed through the same glue the
//! listener runs ([`apply_portal_snapshot`]).

use crosshook_core::platform::portals::settings::{
    Appearance, PortalContrast, PortalReducedMotion,
};
use crosshook_core::settings::{HighContrastPreference, ReducedMotionPreference};
use crosshook_view_model::settings::{ContrastChoice, DensityChoice, MotionChoice};
use crosshook_widgets::theme::{Contrast, Density, Theme, ThemeOptions};
use gpui::TestAppContext;

use super::apply_portal_snapshot;
use crate::app::apply_theme;
use crate::bridge::theme_prefs::PortalAppearance;
use crate::bridge::{settings_host, Session};
use crate::testing::{fixture_app, fixture_session, initialize, FixtureApp};

/// What the theme and gpui currently say about contrast and motion.
#[derive(Debug, PartialEq, Eq)]
struct Live {
    contrast: Contrast,
    theme_reduced_motion: bool,
    gpui_reduce_motion: bool,
}

fn live(cx: &mut TestAppContext) -> Live {
    cx.update(|cx| Live {
        contrast: Theme::global(cx).options().contrast,
        theme_reduced_motion: Theme::global(cx).options().reduced_motion,
        gpui_reduce_motion: cx.reduce_motion(),
    })
}

const OFF: Live = Live {
    contrast: Contrast::Standard,
    theme_reduced_motion: false,
    gpui_reduce_motion: false,
};
const ON: Live = Live {
    contrast: Contrast::High,
    theme_reduced_motion: true,
    gpui_reduce_motion: true,
};

/// The session's startup state, installed the way `install_theme` does. The fixture owns the
/// runtime and stores the session uses: keep it alive for the test.
fn start(
    cx: &mut TestAppContext,
    contrast: HighContrastPreference,
    motion: ReducedMotionPreference,
) -> (FixtureApp, Session) {
    let fixture = fixture_app().unwrap();
    let session = fixture_session(&fixture);
    session.update_live(
        contrast,
        motion,
        Density::Comfortable,
        1.0,
        Default::default(),
    );
    cx.update(|cx| {
        initialize(cx);
        apply_theme(session.theme_options(), cx);
    });
    (fixture, session)
}

fn portal(cx: &mut TestAppContext, session: &Session, high: bool, reduced: bool) {
    let appearance = Appearance {
        contrast: if high {
            PortalContrast::High
        } else {
            PortalContrast::NoPreference
        },
        reduced_motion: if reduced {
            PortalReducedMotion::Reduced
        } else {
            PortalReducedMotion::NoPreference
        },
        ..Appearance::default()
    };
    cx.update(|cx| apply_portal_snapshot(session, appearance, cx));
}

/// Classic: preferences.a11y › "useHighContrastTheme sets theme attribute for manual on" and
/// "useMotionAttributeSync writes resolved attribute".
#[gpui::test]
fn apply_theme_reaches_the_theme_and_gpuis_reduce_motion(cx: &mut TestAppContext) {
    cx.update(|cx| {
        initialize(cx);
        apply_theme(
            ThemeOptions {
                contrast: Contrast::High,
                reduced_motion: true,
                ..ThemeOptions::default()
            },
            cx,
        );
    });
    assert_eq!(live(cx), ON);
    cx.update(|cx| apply_theme(ThemeOptions::default(), cx));
    assert_eq!(live(cx), OFF);
}

/// Classic: preferences.a11y › "useHighContrastTheme sets theme attribute for manual on" (the
/// Settings side: an appearance change through the settings host leaves the global theme in
/// high contrast and reduced motion, and a later OS snapshot does not undo it).
#[gpui::test]
fn a_settings_appearance_change_sets_the_global_theme_and_survives_os_snapshots(
    cx: &mut TestAppContext,
) {
    let (_fixture, session) = start(
        cx,
        HighContrastPreference::Off,
        ReducedMotionPreference::Full,
    );
    assert_eq!(live(cx), OFF);
    let on_appearance = settings_host(&session)
        .on_appearance
        .expect("the production host wires appearance edits");
    cx.update(|cx| {
        on_appearance(
            ContrastChoice::On,
            MotionChoice::Reduced,
            DensityChoice::Comfortable,
            1.0,
            Default::default(),
            cx,
        );
    });
    assert_eq!(live(cx), ON);

    // The OS reporting no preference must not undo the explicit choice.
    portal(cx, &session, false, false);
    assert_eq!(live(cx), ON);

    // And an explicit off beats an OS that asks for high contrast and reduced motion.
    cx.update(|cx| {
        on_appearance(
            ContrastChoice::Off,
            MotionChoice::Full,
            DensityChoice::Comfortable,
            1.0,
            Default::default(),
            cx,
        );
    });
    portal(cx, &session, true, true);
    assert_eq!(live(cx), OFF);
}

/// Classic: preferences.a11y › "useHighContrastTheme auto follows forced-colors", "auto flips
/// on live change event" and "useMotionAttributeSync writes resolved attribute".
#[gpui::test]
fn auto_preferences_follow_each_portal_snapshot_live(cx: &mut TestAppContext) {
    let (_fixture, session) = start(
        cx,
        HighContrastPreference::Auto,
        ReducedMotionPreference::Auto,
    );
    assert_eq!(live(cx), OFF, "no OS preference before the portal answers");

    portal(cx, &session, true, true);
    assert_eq!(live(cx), ON);
    assert_eq!(
        session.current_portal(),
        PortalAppearance {
            high_contrast: true,
            reduced_motion: true,
        }
    );

    // Each setting flips on its own.
    portal(cx, &session, true, false);
    assert_eq!(
        live(cx),
        Live {
            contrast: Contrast::High,
            theme_reduced_motion: false,
            gpui_reduce_motion: false,
        }
    );
    portal(cx, &session, false, true);
    assert_eq!(
        live(cx),
        Live {
            contrast: Contrast::Standard,
            theme_reduced_motion: true,
            gpui_reduce_motion: true,
        }
    );
    portal(cx, &session, false, false);
    assert_eq!(live(cx), OFF);
}

/// Classic: preferences.a11y › "useHighContrastTheme manual off beats prefers-contrast" and
/// "manual full beats OS reduce".
#[gpui::test]
fn explicit_preferences_ignore_portal_snapshots(cx: &mut TestAppContext) {
    let (_fixture, session) = start(
        cx,
        HighContrastPreference::Off,
        ReducedMotionPreference::Full,
    );
    portal(cx, &session, true, true);
    assert_eq!(live(cx), OFF);

    session.update_live(
        HighContrastPreference::On,
        ReducedMotionPreference::Reduced,
        Density::Comfortable,
        1.0,
        Default::default(),
    );
    portal(cx, &session, false, false);
    assert_eq!(live(cx), ON);
}

/// Classic: preferences.a11y › "matchMedia absent degrades to contrast off and motion full".
///
/// The listener publishes the default appearance when the portal cannot be read
/// (`run_portal`), and publishes nothing when it cannot be reached: both leave `auto`
/// at contrast off and motion full. (The D-Bus failure itself is not provoked here.)
#[gpui::test]
fn an_unreadable_portal_leaves_the_default_appearance(cx: &mut TestAppContext) {
    let (_fixture, session) = start(
        cx,
        HighContrastPreference::Auto,
        ReducedMotionPreference::Auto,
    );
    assert_eq!(session.current_portal(), PortalAppearance::default());
    assert_eq!(live(cx), OFF, "never reached: nothing was published");

    cx.update(|cx| apply_portal_snapshot(&session, Appearance::default(), cx));
    assert_eq!(live(cx), OFF, "read failed: the default snapshot");
    assert_eq!(session.current_portal(), PortalAppearance::default());

    // A later good read still applies, so the failure was not sticky.
    portal(cx, &session, true, true);
    assert_eq!(live(cx), ON);
}
