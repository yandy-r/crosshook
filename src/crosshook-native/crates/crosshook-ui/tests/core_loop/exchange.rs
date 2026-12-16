//! Exchange in the core loop (M2-09): Mark Known-Good from the Hero Detail
//! header, over the real `ProfileWriter`.
//!
//! Export TOML, Community Export and Import Legacy live in the profile
//! workspace's actions bar (`tests/profile_exchange.rs`, with Classic twins);
//! in the shell that bar is mounted in Hero Detail's Profiles tab by YAN-2782.

use crate::support::*;
use gpui::TestAppContext;

const TRAINER: &str = "/trainers/known-good/trainer.exe";

#[gpui::test]
fn mark_known_good_from_the_hero_tags_the_newest_revision_and_toasts(cx: &mut TestAppContext) {
    let h = open(cx);
    let twin = h.twin();
    // A save records a revision; Mark Known-Good tags the
    // newest one. The native save is the Trainer tab's inline edit.
    h.open_hero(cx, PROFILE);
    h.sim.click(cx, "hero.tab.3");
    h.settle(cx, |shell, cx| {
        let hero = shell.hero().unwrap();
        let trainer = hero.read(cx).trainer();
        trainer.read(cx).draft().is_some() && !trainer.read(cx).has_unsaved()
    });
    h.sim.click(cx, "hero.trainer.path");
    h.replace_focused_text(cx, TRAINER);
    h.trainer_written(cx, PROFILE, TRAINER);
    assert!(
        config_history(h.app(), PROFILE)
            .iter()
            .all(|revision| !revision.is_last_known_working),
        "the save recorded a revision; nothing is known-good yet"
    );

    assert!(!h.toast_shown(cx), "no toast before marking known-good");
    h.sim.click(cx, "hero.known-good");
    // The persisted SQLite flag can become visible before the foreground
    // completion callback renders the confirmation toast: wait for both without
    // advancing the test clock (which could dismiss the toast).
    h.settle_window(cx, |h, cx| {
        h.toast_shown(cx)
            && config_history(h.app(), PROFILE)
                .first()
                .is_some_and(|revision| revision.is_last_known_working)
    });
    let native = config_history(h.app(), PROFILE);
    assert!(
        native
            .first()
            .is_some_and(|revision| revision.is_last_known_working),
        "newest revision marked known-good: {native:?}"
    );
    assert!(
        native[1..]
            .iter()
            .all(|revision| !revision.is_last_known_working),
        "only the newest revision: {native:?}"
    );
    assert!(h.toast_shown(cx), "the confirmation toast");

    // Classic's `profile_mark_known_good` leaves the same flags for that save.
    classic_trainer_save(twin.app(), PROFILE, |profile| {
        profile.trainer.path = TRAINER.to_owned();
    });
    let app = twin.app().clone();
    block_on(twin.app(), async move {
        app.services()
            .profiles
            .mark_latest_known_good(PROFILE.to_owned())
            .await
    })
    .unwrap();
    let classic = config_history(twin.app(), PROFILE);
    let flags = |history: &[crosshook_app::services::profiles::ConfigRevisionSummary]| {
        history
            .iter()
            .map(|revision| revision.is_last_known_working)
            .collect::<Vec<_>>()
    };
    assert_eq!(flags(&native), flags(&classic));
    assert_eq!(
        uproot(&toml(&h.dir(), PROFILE), h.root()),
        uproot(&toml(&profiles_dir(&twin), PROFILE), twin.root())
    );
}
