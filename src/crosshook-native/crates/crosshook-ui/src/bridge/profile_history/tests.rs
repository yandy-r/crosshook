//! Fixture writes use the real service. Wait on GPUI editor notifications
//! with a real timeout so a dropped app event fails without any sleeps.

use std::time::Duration;

use crosshook_core::profile::GameProfile;
use crosshook_view_model::profile::editor::{LoadState, ProfileField};
use gpui::{Entity, VisualTestContext};

use crate::bridge::fixture::FixtureApp;
use crate::screens::profiles::editor::ProfileEditorView;

pub(crate) fn fixture_history(fixture: &FixtureApp, before: &str, after: &str) {
    let writer = fixture.app().services().profiles.clone();
    let before = before.to_owned();
    let after = after.to_owned();
    let mut profile = GameProfile::default();
    profile.game.executable_path = fixture
        .root()
        .join("game.exe")
        .to_string_lossy()
        .into_owned();
    profile.launch.method = "native".to_owned();
    gpui::block_on(fixture.app().spawn(async move {
        for name in [before, after] {
            profile.game.name = name;
            writer.save("alpha".into(), profile.clone()).await.unwrap();
        }
    }))
    .unwrap();
}

pub(crate) fn wait_for_editor_name(
    cx: &mut VisualTestContext,
    fixture: &FixtureApp,
    editor: &Entity<ProfileEditorView>,
    name: &'static str,
) {
    let matches = move |editor: &ProfileEditorView| {
        let editor = editor.editor();
        editor.load_state() == &LoadState::Ready
            && editor.draft().text(ProfileField::GameName) == Some(name)
    };
    if editor.read_with(cx, |editor, _| matches(editor)) {
        return;
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut tx = Some(tx);
    let _observation = cx.update(|_, cx| {
        cx.observe(editor, move |editor, cx| {
            if matches(editor.read(cx)) {
                if let Some(tx) = tx.take() {
                    _ = tx.send(());
                }
            }
        })
    });
    let wait = fixture
        .app()
        .spawn(async move { tokio::time::timeout(Duration::from_secs(10), rx).await });
    cx.update(|_, cx| cx.foreground_executor().clone())
        .block_test(wait)
        .unwrap()
        .expect("editor refreshed")
        .unwrap();
}
