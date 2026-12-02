//! The Install & Run core loop (YAN-901): a real installer run through the
//! production `InstallService`, the review it opens, and the save through the
//! real `ProfileWriter` — after which the Library lists the profile and the
//! shell opens its Hero page on the Profiles tab, with Back returning to the
//! Install page's tab.

use std::os::unix::fs::PermissionsExt as _;
use std::rc::Rc;

use crosshook_ui::bridge::{AppInstall, AppInstallReview};
use crosshook_ui::platform::clipboard::MemoryClipboard;
use crosshook_ui::screens::install::InstallHost;
use crosshook_ui::shell::Route as ShellRoute;
use crosshook_ui::testing::{fixture_app, fixture_session};
use crosshook_view_model::hero::HeroTab;
use crosshook_view_model::install::{InstallField, InstallIntent, InstallStage, InstallTab};
use crosshook_view_model::library::LoadState;
use gpui::{TestAppContext, VisualTestContext};

use crate::support::*;

const PROFILE: &str = "installed-game";

/// The fake Proton and installer, as the bridge suite uses them.
struct Media {
    _root: tempfile::TempDir,
    installer: std::path::PathBuf,
    proton: std::path::PathBuf,
}

impl Media {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let installer = root.path().join("Setup.exe");
        std::fs::write(&installer, b"MZ").unwrap();
        let proton = root.path().join("proton");
        std::fs::write(
            &proton,
            "#!/bin/sh\necho extracting\nmkdir -p \"$WINEPREFIX/drive_c/Games/Installed\"\necho game > \"$WINEPREFIX/drive_c/Games/Installed/Game.exe\"\nexit 0\n",
        )
        .unwrap();
        std::fs::set_permissions(&proton, std::fs::Permissions::from_mode(0o755)).unwrap();
        Self {
            _root: root,
            installer,
            proton,
        }
    }
}

#[gpui::test]
fn saving_the_review_opens_the_profile_once_the_library_lists_it(cx: &mut TestAppContext) {
    let fixture_app = fixture_app().unwrap();
    let session = fixture_session(&fixture_app);
    let port = Rc::new(AppInstall::new(&session));
    let host = InstallHost {
        run: port.clone(),
        install: port.clone(),
        update: port,
        review: Rc::new(AppInstallReview::for_fixture(&fixture_app)),
        chooser: Rc::new(crosshook_ui::bridge::UnavailableChooser),
        clipboard: Rc::new(MemoryClipboard::default()),
        on_tab: None,
        on_saved: None,
    };
    let h = open_with_install(cx, host, fixture_app);
    let media = Media::new();
    // Keep `fixture_app` alive: the service port and review save use it.

    h.sim.click(cx, "nav.install");
    let screen = h.shell.read_with(cx, |shell, _| {
        shell.install().cloned().expect("the Install screen")
    });
    // The page opens on Install; selecting Update and coming back is one
    // history entry each, restored by Back.
    h.sim.click(cx, "install.tabs.1");
    h.sim.click(cx, "install.tabs.0");
    assert_eq!(
        screen.read_with(cx, |screen, _| screen.tab()),
        InstallTab::Install
    );

    // Fill the form; the suggested prefix arrives after the debounce.
    for (field, value) in [
        (InstallField::ProfileName, PROFILE),
        (InstallField::DisplayName, "Installed Game"),
        (
            InstallField::InstallerPath,
            &media.installer.display().to_string(),
        ),
        (
            InstallField::ProtonPath,
            &media.proton.display().to_string(),
        ),
    ] {
        screen.update(cx, |screen, cx| {
            screen.send_install(
                InstallIntent::SetField {
                    field,
                    value: value.to_owned(),
                },
                cx,
            );
        });
    }
    h.settle(cx, |_, cx| {
        screen.read_with(cx, |screen, _| screen.install_model().can_start())
    });
    screen.update(cx, |screen, cx| {
        screen.send_install(InstallIntent::StartConfirmed, cx);
    });
    // The real installer runs; its result opens the review once.
    h.settle(cx, |_, cx| {
        screen.read_with(cx, |screen, _| {
            screen.install_model().stage() == InstallStage::ReviewRequired
        })
    });
    h.settle_window(cx, |h, cx| h.depth(cx) == 1);
    // Enter in the name field saves through ProfileWriter; the Library lists
    // the profile and the shell opens its page once it does.
    screen.update(
        cx,
        crosshook_ui::screens::install::InstallScreen::save_review_for_test,
    );
    h.settle(cx, |shell, cx| {
        shell.route_state().hero.is_some()
            && library(shell, cx).load_state() == LoadState::Loaded
            && library(shell, cx).profile(PROFILE).is_some()
    });
    h.shell.read_with(cx, |shell, cx| {
        let hero = shell
            .route_state()
            .hero
            .clone()
            .expect("the profile's page opened");
        assert_eq!(hero.profile, PROFILE);
        assert_eq!(hero.tab, HeroTab::Profiles);
        assert!(
            library(shell, cx).profile(PROFILE).is_some(),
            "the Library lists the saved profile"
        );
        assert!(shell.pending_open().is_none(), "the slot is consumed");
    });
    // The profile is on disk, and Back returns to the Install page.
    let written = h.names(cx);
    assert!(written.contains(&PROFILE.to_owned()), "{written:?}");
    h.sim.tap_key(cx, "alt-left");
    h.settle(cx, |shell, _| shell.route() == ShellRoute::Install);
    h.shell.read_with(cx, |shell, _| {
        assert_eq!(shell.route(), ShellRoute::Install);
    });
}

#[gpui::test]
fn a_saved_destination_checks_the_already_loaded_library(cx: &mut TestAppContext) {
    let h = open(cx);
    assert_eq!(
        h.shell
            .read_with(cx, |shell, cx| library(shell, cx).load_state()),
        LoadState::Loaded
    );

    // The profile-change refresh has already finished when the save callback
    // records its destination; no later Library change will rescue it.
    let mut window_cx = VisualTestContext::from_window(h.sim.window(), cx);
    h.shell.update_in(&mut window_cx, |shell, window, cx| {
        shell.record_saved_profile_for_test(crate::support::PROFILE, window, cx);
    });
    drop(window_cx);
    cx.run_until_parked();

    h.shell.read_with(cx, |shell, _| {
        let hero = shell
            .route_state()
            .hero
            .as_ref()
            .expect("the loaded Library opens the destination immediately");
        assert_eq!(hero.profile, crate::support::PROFILE);
        assert_eq!(hero.tab, HeroTab::Profiles);
        assert!(shell.pending_open().is_none(), "the slot is consumed");
    });
}

#[gpui::test]
fn a_user_navigation_cancels_a_pending_open(cx: &mut TestAppContext) {
    let h = open(cx);
    // With no Library change in sight, a pending open waits; a user
    // navigation elsewhere drops it.
    h.shell.update(cx, |shell, _| {
        shell.set_pending_open_for_test("ghost");
    });
    h.sim.click(cx, "nav.health");
    assert!(h
        .shell
        .read_with(cx, |shell, _| shell.pending_open().is_none()));
}
