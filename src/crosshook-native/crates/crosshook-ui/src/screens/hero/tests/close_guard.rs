//! Closing the window over launch option edits that cannot be written
//! (YAN-3234): the close asks Keep my changes, Reload from disk or Discard for
//! a conflict, Retry or Discard for a failed write, and finishes once the
//! choice lands. Stay open (or Escape) keeps the window and the edits.

use crosshook_widgets::form::KeyValueRow;

use super::launch_options::{fake_options, open_with_options, options, walk_to_launch_options};
use super::*;
use crate::screens::launch::subtabs::tests::{self as subtab_tests, edit_rows};
use crate::screens::launch::subtabs::LaunchSubTabs;

/// The hero on alpha's Launch options with an unblurred Environment edit
/// `A=1`, so only the close's flush writes it.
pub(super) fn with_pending_edit(
    cx: &mut TestAppContext,
) -> (Entity<Shell>, &mut VisualTestContext, subtab_tests::Fake) {
    let (view, cx, fake) = open_with_options(cx);
    enter_alpha(&view, cx);
    walk_to_launch_options(&view, cx);
    let options = options(&view, cx);
    edit_rows(&options, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&options, vec![KeyValueRow::new("A", "1")], None, cx);
    (view, cx, fake)
}

/// Asks to close the window: it must stay open while the edits settle.
fn request_close(cx: &mut VisualTestContext) {
    assert!(!cx.simulate_close(), "the close waits for the write");
    settle(cx);
}

pub(super) fn depth(view: &Entity<Shell>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |shell, cx| shell.overlays().depth(cx))
}

/// The close prompt's button `suffix`, from the prompt's first focus, Stay open.
fn prompt_button(view: &Entity<Shell>, cx: &mut VisualTestContext, suffix: &str) -> String {
    let focused = focused(view, cx).expect("the close prompt holds focus");
    let prefix = focused
        .strip_suffix(".stay")
        .unwrap_or_else(|| panic!("the close prompt starts on Stay open, not {focused}"));
    format!("{prefix}.{suffix}")
}

fn press(view: &Entity<Shell>, cx: &mut VisualTestContext, suffix: &str) {
    let id = prompt_button(view, cx, suffix);
    focus(view, cx, id);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

pub(super) fn window_open(cx: &VisualTestContext) -> bool {
    !cx.windows().is_empty()
}

#[gpui::test]
fn a_conflict_on_close_asks_and_keep_my_changes_writes_then_closes(cx: &mut TestAppContext) {
    let (view, cx, fake) = with_pending_edit(cx);
    fake.0.borrow_mut().changed = true;
    request_close(cx);
    assert!(window_open(cx), "the conflict keeps the window open");
    assert!(fake.0.borrow().saves.is_empty());
    // The Environment tab's own conflict dialog, and the close prompt over it.
    assert_eq!(depth(&view, cx), 2);
    // Each choice is offered.
    let ids: Vec<String> = ["discard", "reload", "keep", "stay"]
        .into_iter()
        .map(|suffix| prompt_button(&view, cx, suffix))
        .collect();
    for id in ids {
        focus(&view, cx, id);
    }
    press(&view, cx, "keep");
    assert_eq!(
        fake.0.borrow().saves.last().cloned(),
        Some(("alpha".to_owned(), subtab_tests::record(&[("A", "1")]))),
        "Keep my changes wrote the edit over the newer file"
    );
    assert!(!window_open(cx), "the window closed once the edit landed");
}

#[gpui::test]
fn reload_from_disk_on_close_drops_the_edit_and_closes(cx: &mut TestAppContext) {
    let (view, cx, fake) = with_pending_edit(cx);
    fake.0.borrow_mut().changed = true;
    request_close(cx);
    press(&view, cx, "reload");
    assert!(fake.0.borrow().saves.is_empty(), "nothing was written");
    assert!(!window_open(cx));
}

#[gpui::test]
fn discard_on_close_closes_without_writing(cx: &mut TestAppContext) {
    let (view, cx, fake) = with_pending_edit(cx);
    fake.0.borrow_mut().changed = true;
    request_close(cx);
    press(&view, cx, "discard");
    assert!(fake.0.borrow().saves.is_empty(), "nothing was written");
    assert!(!window_open(cx));
}

#[gpui::test]
fn stay_open_keeps_the_window_and_the_next_close_asks_again(cx: &mut TestAppContext) {
    let (view, cx, fake) = with_pending_edit(cx);
    fake.0.borrow_mut().changed = true;
    request_close(cx);
    press(&view, cx, "stay");
    assert!(window_open(cx));
    assert_eq!(
        depth(&view, cx),
        1,
        "only the tab's conflict dialog is left"
    );
    let conflict = options(&view, cx).read_with(cx, |o, cx| o.environment().read(cx).conflict());
    assert!(conflict, "the conflict and the edit are still there");
    // Escape the tab's dialog too, then close again: the prompt comes back.
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert_eq!(depth(&view, cx), 0);
    request_close(cx);
    assert_eq!(depth(&view, cx), 1, "the close prompt opened again");
    press(&view, cx, "keep");
    assert!(!window_open(cx));
}

#[gpui::test]
fn a_failed_write_on_close_offers_retry_then_closes(cx: &mut TestAppContext) {
    let (view, cx, fake) = with_pending_edit(cx);
    // Only the next write fails: Retry's write lands.
    fake.0.borrow_mut().fail = true;
    request_close(cx);
    assert!(window_open(cx));
    assert_eq!(depth(&view, cx), 1, "the close prompt, no conflict dialog");
    let reload = prompt_button(&view, cx, "reload");
    let has_reload = view.update_in(cx, |shell, window, cx| {
        shell.focus_control(&FocusId::new(reload.clone()), window, cx)
    });
    assert!(!has_reload, "a failed write offers no Reload from disk");
    press(&view, cx, "retry");
    assert_eq!(
        fake.0.borrow().saves.last().cloned(),
        Some(("alpha".to_owned(), subtab_tests::record(&[("A", "1")])))
    );
    assert!(!window_open(cx));
}

#[gpui::test]
fn a_rolled_back_optimization_write_on_close_offers_retry_then_closes(cx: &mut TestAppContext) {
    let (view, cx, fake) = open_with_options(cx);
    enter_alpha(&view, cx);
    walk_to_launch_options(&view, cx);
    let optimizations = options(&view, cx).read_with(cx, |o, _| o.optimizations().clone());
    // The toggle's write fails: the draft rolls back and only the chip's
    // Retry still holds the edit, so the machine reports nothing to write.
    fake.0.borrow_mut().fail = true;
    optimizations.update(cx, |tab, cx| tab.toggle("hud", true, cx));
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(3));
    settle(cx);
    assert!(
        fake.0.borrow().optimization_saves.is_empty(),
        "the write failed"
    );
    request_close(cx);
    assert!(
        window_open(cx),
        "the close asks instead of dropping the edit"
    );
    assert_eq!(depth(&view, cx), 1, "the close prompt");
    press(&view, cx, "retry");
    let saves = fake.0.borrow().optimization_saves.clone();
    assert_eq!(
        saves
            .last()
            .map(|(name, record)| (name.as_str(), record.enabled_option_ids.clone())),
        Some(("alpha", vec!["hud".to_owned()]))
    );
    assert!(!window_open(cx));
}

#[gpui::test]
fn a_failed_profile_editor_write_on_close_offers_retry_then_closes(cx: &mut TestAppContext) {
    use super::profile_navigation::{edit, open_editor};

    let (view, editor, backend, cx) = open_editor(cx);
    edit(&editor, "closing draft", cx);
    request_close(cx);
    backend.answer("closing draft", false, cx);
    assert!(window_open(cx), "the failed write keeps the window open");
    assert_eq!(depth(&view, cx), 1, "the close prompt opened");
    press(&view, cx, "retry");
    backend.respond("closing draft", true);
    cx.run_until_parked();
    assert!(!window_open(cx), "the window closed once the retry landed");
}

#[gpui::test]
fn a_profile_editor_conflict_on_close_keeps_my_changes_then_closes(cx: &mut TestAppContext) {
    use super::profile_navigation::{edit, open_editor};

    let (view, editor, backend, cx) = open_editor(cx);
    edit(&editor, "closing draft", cx);
    request_close(cx);
    backend.respond_changed_on_disk("closing draft", cx);
    assert!(window_open(cx));
    assert!(editor.read_with(cx, |editor, _| editor.has_conflict()));
    let top = depth(&view, cx);
    assert!(top >= 1, "the close prompt opened");
    press(&view, cx, "keep");
    // The editor's own conflict dialog closed with the conflict.
    assert!(!editor.read_with(cx, |editor, _| editor.has_conflict()));
    assert_eq!(depth(&view, cx), 0, "no dialog is left behind");
    backend.respond("closing draft", true);
    cx.run_until_parked();
    assert!(
        !window_open(cx),
        "the window closed once Keep my changes landed"
    );
}

#[gpui::test]
fn a_close_requested_while_writes_settle_still_closes_once(cx: &mut TestAppContext) {
    let (view, cx, fake) = with_pending_edit(cx);
    fake.0.borrow_mut().hold = true;
    request_close(cx);
    // The write is still running: a second close starts a fresh attempt.
    request_close(cx);
    assert_eq!(depth(&view, cx), 0, "no prompt while the write runs");
    let release = fake.0.borrow_mut().held.remove(0);
    release.send(()).expect("write waiting");
    cx.run_until_parked();
    assert_eq!(
        fake.0.borrow().saves.last().cloned(),
        Some(("alpha".to_owned(), subtab_tests::record(&[("A", "1")])))
    );
    assert!(!window_open(cx));
}

#[gpui::test]
fn escape_on_the_close_prompt_keeps_the_window_and_the_next_close_asks(cx: &mut TestAppContext) {
    let (view, cx, fake) = with_pending_edit(cx);
    fake.0.borrow_mut().fail = true;
    request_close(cx);
    assert_eq!(depth(&view, cx), 1);
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert_eq!(depth(&view, cx), 0);
    assert!(window_open(cx));
    // The next close writes again; it fails too, so the prompt comes back.
    fake.0.borrow_mut().fail = true;
    request_close(cx);
    assert_eq!(depth(&view, cx), 1, "the close prompt opened again");
    press(&view, cx, "retry");
    assert!(!window_open(cx));
}

/// Opens the profile editor with both the Launch options and Trainer ports.
fn with_all_editors(
    cx: &mut TestAppContext,
) -> (
    Entity<Shell>,
    Entity<crate::screens::profiles::editor::ProfileEditorView>,
    super::profile_navigation::EditorBackend,
    subtab_tests::Fake,
    super::super::trainer_tab::tests::Fake,
    &mut VisualTestContext,
) {
    use super::profile_navigation::open_editor_with;

    let launch = fake_options();
    let trainer = super::super::trainer_tab::tests::Fake::default();
    let (view, editor, backend, cx) = open_editor_with(
        cx,
        |_, _| {},
        |host| {
            let hero = host.hero.as_mut().expect("Hero host");
            hero.launch_options = Some(subtab_tests::host(&launch));
            hero.trainer = Some(Rc::new(trainer.clone()));
        },
    );
    walk_to_launch_options(&view, cx);
    walk_to_trainer(&view, cx);
    focus(&view, cx, EDIT_ID);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(tab(&view, cx), Some(HeroTab::Profiles));
    assert_eq!(
        hero(&view, cx).read_with(cx, |hero, cx| {
            hero.profile_workspace().unwrap().read(cx).editor().clone()
        }),
        editor
    );
    (view, editor, backend, launch, trainer, cx)
}

fn walk_to_trainer(view: &Entity<Shell>, cx: &mut VisualTestContext) {
    focus(view, cx, tab_focus_id(0));
    cx.simulate_keystrokes("right right right");
    settle(cx);
    assert_eq!(tab(view, cx), Some(HeroTab::Trainer));
}

#[gpui::test]
fn an_unblurred_environment_edit_during_the_final_settle_is_saved(cx: &mut TestAppContext) {
    use super::profile_navigation::edit;

    let (view, editor, backend, launch, _, cx) = with_all_editors(cx);
    let options = options(&view, cx);
    let optimizations = options.read_with(cx, |tabs, _| tabs.optimizations().clone());
    edit(&editor, "closing draft", cx);
    request_close(cx);

    // The first Launch options settle has answered. Queue two section edits
    // while the guard waits for the profile editor, then hold the final writes.
    edit_rows(&options, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(
        &options,
        vec![KeyValueRow::new("A", "1"), KeyValueRow::new("", "")],
        Some(0),
        cx,
    );
    optimizations.update(cx, |tab, cx| tab.toggle("hud", true, cx));
    launch.0.borrow_mut().hold = true;
    backend.respond("closing draft", true);
    cx.run_until_parked();
    assert_eq!(launch.0.borrow().saves.len(), 1);
    assert_eq!(launch.0.borrow().optimization_saves.len(), 1);
    assert_eq!(launch.0.borrow().held.len(), 2);

    let environment = launch.0.borrow_mut().held.remove(0);
    environment.send(()).expect("Environment write waiting");
    cx.run_until_parked();
    assert!(window_open(cx), "Optimizations is still settling");
    edit_rows(
        &options,
        vec![KeyValueRow::new("A", "1"), KeyValueRow::new("B", "2")],
        None,
        cx,
    );
    let optimizations = launch.0.borrow_mut().held.remove(0);
    launch.0.borrow_mut().hold = false;
    optimizations.send(()).expect("Optimizations write waiting");
    cx.run_until_parked();

    assert_eq!(
        launch.0.borrow().saves.last().cloned(),
        Some((
            "alpha".into(),
            subtab_tests::record(&[("A", "1"), ("B", "2")])
        )),
        "the late row was saved before close"
    );
    assert!(!window_open(cx));
}

#[gpui::test]
fn a_stalled_write_opens_the_close_prompt_even_after_another_request(cx: &mut TestAppContext) {
    let (view, cx, fake) = with_pending_edit(cx);
    fake.0.borrow_mut().hold = true;
    request_close(cx);
    cx.executor().advance_clock(Duration::from_secs(4));
    request_close(cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    settle(cx);
    assert_eq!(depth(&view, cx), 0, "the first deadline was superseded");

    cx.executor().advance_clock(Duration::from_secs(4));
    settle(cx);
    assert_eq!(depth(&view, cx), 1, "the stalled write opened a prompt");

    fake.0
        .borrow_mut()
        .held
        .remove(0)
        .send(())
        .expect("write waiting");
    cx.run_until_parked();
    assert!(
        window_open(cx),
        "a late completion did not close the prompt"
    );
    assert_eq!(depth(&view, cx), 1);
    press(&view, cx, "discard");
    assert!(!window_open(cx));
}

#[gpui::test]
fn discard_stops_launch_and_trainer_debounces_while_the_editor_finishes(cx: &mut TestAppContext) {
    use super::super::trainer_tab::tests::edit_path;
    use super::profile_navigation::edit;

    let (view, editor, backend, launch, trainer, cx) = with_all_editors(cx);
    let options = options(&view, cx);
    let trainer_tab = hero(&view, cx).read_with(cx, |hero, _| hero.trainer().clone());

    // Open the prompt from a failed Optimizations write, then put an editor
    // write in flight so it holds the window open after Discard.
    launch.0.borrow_mut().fail = true;
    let optimizations = options.read_with(cx, |tabs, _| tabs.optimizations().clone());
    optimizations.update(cx, |tab, cx| tab.toggle("hud", true, cx));
    request_close(cx);
    assert_eq!(depth(&view, cx), 1);
    edit(&editor, "already writing", cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(editor.read_with(cx, |editor, _| editor.is_autosaving()));

    edit_rows(&options, vec![KeyValueRow::new("A", "2")], Some(0), cx);
    edit_path(&trainer_tab, "/discard-this.exe", cx);
    assert!(options.read_with(cx, LaunchSubTabs::has_unsaved));
    assert!(trainer_tab.read_with(cx, |trainer, _| trainer.has_unsaved()));
    assert!(launch.0.borrow().saves.is_empty());
    assert_eq!(trainer.attempts(), 0);
    press(&view, cx, "discard");
    assert!(window_open(cx), "the editor's write is still running");
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();

    assert!(
        launch.0.borrow().saves.is_empty(),
        "discarded row was not saved"
    );
    assert_eq!(trainer.attempts(), 0, "discarded Trainer edit was not sent");
    backend.respond("already writing", true);
    cx.run_until_parked();
    assert!(!window_open(cx));
}

#[gpui::test]
fn a_failed_trainer_write_on_close_offers_retry_then_closes(cx: &mut TestAppContext) {
    use super::super::trainer_tab::tests::{edit_path, Fake};

    let fake = Fake::default();
    let (mut host, _) = shell_host();
    host.hero.as_mut().expect("Hero host").trainer = Some(Rc::new(fake.clone()));
    let (view, cx) = open_with_host(cx, host);
    enter_alpha(&view, cx);
    walk_to_trainer(&view, cx);
    let trainer = hero(&view, cx).read_with(cx, |hero, _| hero.trainer().clone());
    edit_path(&trainer, "/keep-this.exe", cx);

    fake.set_fail(true);
    request_close(cx);
    assert_eq!(fake.attempts(), 1, "close flushed the Trainer draft");
    assert_eq!(depth(&view, cx), 1, "the Trainer failure opened a prompt");
    fake.set_fail(false);
    press(&view, cx, "retry");
    assert_eq!(fake.attempts(), 2);
    assert_eq!(fake.last_saved_path().as_deref(), Some("/keep-this.exe"));
    assert!(!window_open(cx));
}

#[gpui::test]
fn discard_closes_after_a_stalled_profile_editor_write(cx: &mut TestAppContext) {
    use super::profile_navigation::{edit, open_editor};

    let (view, editor, backend, cx) = open_editor(cx);
    edit(&editor, "stalled editor write", cx);
    request_close(cx);
    cx.executor().advance_clock(Duration::from_secs(5));
    settle(cx);
    assert_eq!(depth(&view, cx), 1);
    press(&view, cx, "discard");
    assert!(window_open(cx), "the running write has time to finish");
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    assert!(
        !window_open(cx),
        "Discard still closes when the editor stalls"
    );
    backend.respond("stalled editor write", true);
    cx.run_until_parked();
}

#[gpui::test]
fn a_row_with_a_value_and_no_key_opens_the_blocked_close_prompt(cx: &mut TestAppContext) {
    let (view, cx, fake) = open_with_options(cx);
    enter_alpha(&view, cx);
    walk_to_launch_options(&view, cx);
    let options = options(&view, cx);
    edit_rows(&options, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&options, vec![KeyValueRow::new("", "unfinished")], None, cx);

    assert!(!cx.simulate_close());
    cx.run_until_parked();
    assert!(window_open(cx), "the invalid edit stays in the window");
    assert_eq!(depth(&view, cx), 1, "the guard asks about the invalid row");
    assert!(fake.0.borrow().saves.is_empty());
    press(&view, cx, "discard");
    assert!(!window_open(cx));
}
