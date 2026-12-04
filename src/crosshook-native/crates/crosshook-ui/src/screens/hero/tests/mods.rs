//! The real registry and scan job driven through Hero Detail's focus layer.

use crate::bridge::hero_mods::{ModProvenance, ProfileModRecord};

use super::*;
use crate::bridge::fixture::{fixture_app, fixture_session, FixtureApp};

fn registry(app: &FixtureApp) -> Vec<ProfileModRecord> {
    let mods = app.app().services().mods.clone();
    gpui::block_on(
        app.app()
            .spawn(async move { mods.list("alpha".into()).await }),
    )
    .unwrap()
    .unwrap()
    .mods
}

fn activate(view: &Entity<Shell>, cx: &mut VisualTestContext, id: &str) {
    focus(view, cx, id.to_owned());
    cx.simulate_keystrokes("enter");
    settle(cx);
}

#[gpui::test]
fn mods_are_edited_detected_reviewed_and_removed(cx: &mut TestAppContext) {
    let app = fixture_app().unwrap();
    let games = app.seed_mod_fixture().unwrap();

    let (mut host, harness) = shell_host();
    harness.backend.borrow_mut().trainer_path =
        games.join("trainer.exe").to_string_lossy().into_owned();
    host.hero.as_mut().unwrap().mods = Some(Rc::new(
        fixture_session(&app).with_synchronous_worker_results(),
    ));
    let (view, cx) = open_with_host(cx, host);
    enter_alpha(&view, cx);
    activate(&view, cx, "hero.tab.3");
    assert_eq!(tab(&view, cx), Some(HeroTab::Trainer));

    activate(&view, cx, "hero.mods.add");
    focus(&view, cx, "hero.mods.form.name");
    cx.simulate_input("My mod");
    settle(cx);
    focus(&view, cx, "hero.mods.form.path.0");
    cx.simulate_input("game.exe");
    settle(cx);
    activate(&view, cx, "hero.mods.form.save");
    let entries = registry(&app);
    assert_eq!(entries[0].name, "My mod");
    assert_eq!(entries[0].paths, ["game.exe"]);
    let id = entries[0].mod_id.clone();

    activate(&view, cx, &format!("hero.mods.{id}.edit"));
    focus(&view, cx, "hero.mods.form.name");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("Renamed mod");
    settle(cx);
    activate(&view, cx, "hero.mods.form.save");
    assert_eq!(registry(&app)[0].name, "Renamed mod");

    activate(&view, cx, "hero.mods.detect");
    let cancel = focused(&view, cx).expect("review has focus");
    let overlay = cancel
        .strip_suffix(".cancel")
        .expect("review starts on Cancel");
    for _ in 0..8 {
        cx.simulate_keystrokes("tab");
        settle(cx);
        assert!(focused(&view, cx).unwrap().starts_with(overlay));
    }
    cx.dispatch_action(DismissOverlayBack);
    settle(cx);
    assert_eq!(focused(&view, cx).as_deref(), Some("hero.mods.detect"));
    assert_eq!(registry(&app).len(), 1);

    activate(&view, cx, "hero.mods.detect");
    let cancel = focused(&view, cx).unwrap();
    let overlay = cancel.strip_suffix(".cancel").unwrap();
    activate(&view, cx, &format!("{overlay}.candidate-1"));
    activate(&view, cx, &format!("{overlay}.register"));
    let entries = registry(&app);
    assert_eq!(entries.len(), 2);
    assert!(entries
        .iter()
        .any(|entry| entry.provenance == ModProvenance::Detected));
    assert_eq!(focused(&view, cx).as_deref(), Some("hero.mods.detect"));

    assert!(
        cx.debug_bounds("hero.mods.advisory.mod_coexistence_injection_vector").is_some(),
        "the Trainer tab renders the same injection advisory as Classic for the copy-to-prefix fixture"
    );

    activate(&view, cx, &format!("hero.mods.{id}.remove"));
    let cancel = focused(&view, cx).unwrap();
    let overlay = cancel.strip_suffix(".cancel").unwrap();
    cx.executor().advance_clock(
        crosshook_widgets::overlay::CONFIRM_ARM_DELAY + std::time::Duration::from_millis(1),
    );
    settle(cx);
    activate(&view, cx, &format!("{overlay}.confirm"));
    assert!(registry(&app).iter().all(|entry| entry.mod_id != id));
    assert!(app.mod_fixture_file_exists("game.exe"));
}
