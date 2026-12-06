//! Launcher export from the profile workspace (M4-08) against the real
//! application services on fixture stores, exporting under a temporary
//! home: "Export Launcher…" writes pending edits and opens the dialog with
//! the derived name; Export writes the same bytes the service previews;
//! Preview copies to the clipboard and saves through the scripted save
//! dialog; Delete needs the confirm; a native profile has no export.

// Test driver: fixture files and waiting on the app runtime from test
// threads, never a UI thread.
#![allow(clippy::disallowed_methods)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_ui::bridge::{
    AppLauncherExport, AppProfileActions, AppProfileAutosave, AppProfileEditor, LocalFuture,
    ProfileChanges, ProfileEditorEffects, UnavailableChooser,
};
use crosshook_ui::platform::clipboard::{Clipboard, MemoryClipboard};
use crosshook_ui::platform::dialogs::{
    DialogKind, FileDialogRequest, FileDialogs, PickOutcome, RecentList, TypedPathError,
};
use crosshook_ui::screens::profiles::workspace::launcher_dialog::{
    CLOSE, EXPORT, NAME_FIELD, PREVIEW,
};
use crosshook_ui::screens::profiles::workspace::{ProfileWorkspaceView, LAUNCHER_ACTION};
use crosshook_ui::testing::{
    a11y_audit, fixture_app, fresh_a11y_tree, open, record_accessibility, FixtureApp, Simulator,
};
use crosshook_view_model::file_dialog::TypedPath;
use crosshook_view_model::profile::editor::{LoadState, OpenTarget};
use crosshook_view_model::profile::launcher_export::{
    Busy, LauncherExportIntent as I, PreviewFile, StatusKind,
};
use crosshook_widgets::text::one_line;
use gpui::accesskit::{Node, NodeId, Role, TreeUpdate};
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};

const PROFILE: &str = "bench-game-0000";

fn recorded_id(keys: &[(String, NodeId)], key: &str) -> NodeId {
    keys.iter()
        .find_map(|(recorded, id)| (recorded == key).then_some(*id))
        .unwrap_or_else(|| panic!("{key} was not recorded: {keys:?}"))
}

fn recorded_node<'a>(update: &'a TreeUpdate, keys: &[(String, NodeId)], key: &str) -> &'a Node {
    let id = recorded_id(keys, key);
    update
        .nodes
        .iter()
        .find_map(|(node_id, node)| (*node_id == id).then_some(node))
        .unwrap_or_else(|| panic!("{key} has no AccessKit node"))
}

/// A save dialog answering from a script.
#[derive(Default)]
struct ScriptedDialogs {
    answers: RefCell<VecDeque<PickOutcome>>,
    requests: RefCell<Vec<FileDialogRequest>>,
}

struct Dialogs(Rc<ScriptedDialogs>);

impl FileDialogs for Dialogs {
    fn pick(&self, request: FileDialogRequest, _: &mut gpui::App) -> LocalFuture<PickOutcome> {
        self.0.requests.borrow_mut().push(request);
        let answer = self
            .0
            .answers
            .borrow_mut()
            .pop_front()
            .unwrap_or(PickOutcome::Cancelled);
        Box::pin(std::future::ready(answer))
    }

    fn resolve_typed(
        &self,
        _: FileDialogRequest,
        _: String,
    ) -> LocalFuture<Result<TypedPath, TypedPathError>> {
        Box::pin(std::future::ready(Err(TypedPathError::NotFound)))
    }

    fn remember(&self, _: RecentList, _: Vec<PathBuf>) {}
}

/// The clipboard the dialog copies into, readable by the test.
struct SharedClipboard(Rc<MemoryClipboard>);

impl Clipboard for SharedClipboard {
    fn write_text(&self, text: &str, cx: &mut gpui::App) {
        self.0.write_text(text, cx);
    }
    fn read_text(&self, cx: &gpui::App) -> Option<String> {
        self.0.read_text(cx)
    }
}

struct Harness {
    fixture: FixtureApp,
    sim: Simulator,
    view: Entity<ProfileWorkspaceView>,
    dialogs: Rc<ScriptedDialogs>,
    clipboard: Rc<MemoryClipboard>,
    home: tempfile::TempDir,
    out: tempfile::TempDir,
}

fn block_on<T: Send + 'static>(
    app: &BootstrappedApp,
    work: impl std::future::Future<Output = T> + Send + 'static,
) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    drop(app.spawn(async move {
        let _ = tx.send(work.await);
    }));
    rx.recv_timeout(Duration::from_secs(10))
        .expect("app work finished")
}

fn harness(cx: &mut TestAppContext) -> Harness {
    cx.executor().allow_parking();
    let fixture = fixture_app().unwrap();
    let home = tempfile::tempdir().unwrap();
    let runner = ProfileEditorEffects::runner(
        AppProfileEditor::for_fixture(&fixture),
        Rc::new(UnavailableChooser),
    );
    let autosave = AppProfileAutosave::for_fixture(&fixture);
    let changes = ProfileChanges::for_fixture(&fixture);
    let actions = AppProfileActions::for_fixture(&fixture);
    let launchers = AppLauncherExport::for_fixture_at(&fixture, home.path());
    let dialogs = Rc::new(ScriptedDialogs::default());
    let shared: Rc<dyn FileDialogs> = Rc::new(Dialogs(dialogs.clone()));
    let clipboard = Rc::new(MemoryClipboard::default());
    let copy = SharedClipboard(clipboard.clone());
    let (sim, view) = open(cx, move |window, cx| {
        cx.new(|cx| {
            let mut view =
                ProfileWorkspaceView::new(runner, autosave, changes, actions, None, window, cx);
            view.attach_launcher_export(Rc::new(launchers), Rc::new(copy), shared, window, cx);
            view
        })
    })
    .unwrap();
    Harness {
        fixture,
        sim,
        view,
        dialogs,
        clipboard,
        home,
        out: tempfile::tempdir().unwrap(),
    }
}

impl Harness {
    fn settle(
        &self,
        cx: &mut TestAppContext,
        done: impl Fn(&ProfileWorkspaceView, &gpui::App) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            cx.run_until_parked();
            self.sim.render(cx);
            if self.view.read_with(cx, |view, cx| done(view, cx)) {
                return;
            }
            cx.executor().advance_clock(Duration::from_millis(50));
            cx.run_until_parked();
            assert!(Instant::now() < deadline, "workspace did not settle");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Gives the fixture profile a prefix (its trainer and Proton come from
    /// the fixture), so it can export, with `method`; then opens it.
    fn ready(&self, cx: &mut TestAppContext, method: &str) {
        let app = self.fixture.app().clone();
        let prefix = self.out.path().join("pfx").to_string_lossy().into_owned();
        let method = method.to_owned();
        block_on(self.fixture.app(), async move {
            let profiles = &app.services().profiles;
            let mut profile = profiles.load(PROFILE.to_owned()).await?;
            profile.runtime.prefix_path = prefix;
            profile.launch.method = method;
            profiles.save(PROFILE.to_owned(), profile).await.map(drop)
        })
        .unwrap();
        let target = OpenTarget::Existing(PROFILE.to_owned());
        self.view.update(cx, |view, cx| view.open(target, cx));
        self.settle(cx, |view, cx| {
            let editor = view.editor().read(cx).editor();
            editor.load_state() == &LoadState::Ready && editor.saved_name() == Some(PROFILE)
        });
    }

    fn send(&self, cx: &mut TestAppContext, intent: I) {
        self.view
            .update(cx, |view, cx| view.launcher_send(intent, cx));
    }

    fn idle(&self, cx: &mut TestAppContext) {
        self.settle(cx, |view, _| {
            view.launcher_model().is_some_and(|m| {
                m.busy().is_none() && !m.is_checking() && (m.context().is_some() || m.unsupported())
            })
        });
    }

    fn depth(&self, cx: &mut TestAppContext) -> usize {
        self.view
            .read_with(cx, |view, cx| view.overlays().depth(cx))
    }

    /// `overlay.<id>.` of the open export dialog, read from the focused
    /// name field.
    fn dialog_prefix(&self, cx: &mut TestAppContext) -> String {
        let path = self.sim.focus_path(cx).expect("a focused control");
        let field = path
            .iter()
            .map(ToString::to_string)
            .find(|id| id.starts_with("overlay.") && id.ends_with(NAME_FIELD))
            .unwrap_or_else(|| panic!("the dialog opens on the name field: {path:?}"));
        field[..field.len() - NAME_FIELD.len()].to_owned()
    }

    fn launchers_dir(&self) -> PathBuf {
        self.home.path().join(".local/share/crosshook/launchers")
    }
}

#[gpui::test]
fn export_writes_the_previewed_files_and_delete_needs_the_confirm(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, "proton_run");
    h.sim
        .click(cx, format!("profile-workspace.{LAUNCHER_ACTION}"));
    h.idle(cx);
    assert_eq!(h.depth(cx), 1, "the export dialog is open");
    let model = h.view.read_with(cx, |v, _| v.launcher_model().unwrap());
    assert_eq!(model.name(), "Bench Game 0000", "Classic's derived name");
    assert_eq!(
        model.context().unwrap().status.kind(),
        StatusKind::NotExported
    );
    assert!(model.can_export());
    let prefix = h.dialog_prefix(cx);

    // Preview first: copy and save each file, nothing is exported.
    h.sim.click(cx, format!("{prefix}{PREVIEW}"));
    h.settle(cx, |view, _| {
        view.launcher_model().is_some_and(|m| m.preview().is_some())
    });
    assert_eq!(h.depth(cx), 2, "the preview opens over the dialog");
    assert!(!h.launchers_dir().exists(), "a preview writes nothing");
    let preview = h
        .view
        .read_with(cx, |v, _| v.launcher_model().unwrap().preview().cloned())
        .unwrap();
    assert_eq!(preview.display_name, "Bench Game 0000 - Trainer");
    h.send(cx, I::Copy(PreviewFile::Script));
    cx.run_until_parked();
    let copied = cx.update(|cx| h.clipboard.read_text(cx));
    assert!(preview.script.starts_with("# Save this file to: "));
    assert_eq!(copied.as_deref(), Some(preview.script.as_str()));

    let saved = h.out.path().join("bench-trainer.sh");
    h.dialogs
        .answers
        .borrow_mut()
        .push_back(PickOutcome::Picked(vec![saved.clone().into()]));
    h.send(cx, I::Save(PreviewFile::Script));
    h.settle(cx, |view, _| {
        view.launcher_model()
            .is_some_and(|m| m.busy() != Some(Busy::Saving(PreviewFile::Script)))
    });
    let saved_script = fs::read_to_string(&saved).unwrap();
    assert!(saved_script.starts_with("#!/usr/bin/env bash\n"));
    assert_eq!(
        h.dialogs.requests.borrow()[0].kind,
        DialogKind::SaveFile {
            suggested_name: Some(format!("{}-trainer.sh", preview.slug))
        }
    );
    h.send(cx, I::ClosePreview);
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 1);

    // Export writes the previewed files (without the placement header).
    h.sim.click(cx, format!("{prefix}{EXPORT}"));
    h.idle(cx);
    let script = h
        .launchers_dir()
        .join(format!("{}-trainer.sh", preview.slug));
    let written = fs::read_to_string(&script).unwrap();
    assert_eq!(
        saved_script, written,
        "save and export write the same script"
    );
    assert!(
        preview.script.ends_with(&written),
        "same script as previewed"
    );
    let model = h.view.read_with(cx, |v, _| v.launcher_model().unwrap());
    assert_eq!(model.message(), Some("Launcher export completed."));
    assert_eq!(model.context().unwrap().status.kind(), StatusKind::Exported);
    assert!(model.can_delete());

    // Delete: Escape on the confirm keeps the files; the armed Delete
    // removes them.
    h.send(cx, I::RequestDelete);
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 2);
    h.sim.tap_key(cx, "escape");
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 1);
    assert!(script.exists(), "Escape deletes nothing");
    h.send(cx, I::RequestDelete);
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 2);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    h.sim.tap_key(cx, "tab");
    h.sim.tap_key(cx, "enter");
    h.idle(cx);
    assert!(!script.exists(), "the confirmed delete removed the script");
    let model = h.view.read_with(cx, |v, _| v.launcher_model().unwrap());
    assert_eq!(model.message(), Some("Launcher deleted."));
    assert_eq!(
        model.context().unwrap().status.kind(),
        StatusKind::NotExported
    );

    h.sim.click(cx, format!("{prefix}{CLOSE}"));
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 0);
}

#[gpui::test]
fn a_native_profile_has_no_launcher_export(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, "native");
    h.sim
        .click(cx, format!("profile-workspace.{LAUNCHER_ACTION}"));
    h.idle(cx);
    let model = h.view.read_with(cx, |v, _| v.launcher_model().unwrap());
    assert!(model.unsupported());
    assert!(!model.can_export());
    h.send(cx, I::Export);
    cx.run_until_parked();
    assert!(!h.launchers_dir().exists());
}

/// Orca on a real display (YAN-3256): gpui exposes no plain text, so every read-only fact in
/// the export dialog is a Label whose value contains the exact visible label and value.
#[gpui::test]
fn the_launcher_export_facts_have_accessible_values(cx: &mut TestAppContext) {
    assert_launcher_facts(cx, "proton_run");
}

#[gpui::test]
fn the_steam_launcher_export_facts_have_accessible_values(cx: &mut TestAppContext) {
    assert_launcher_facts(cx, "steam_applaunch");
}

fn assert_launcher_facts(cx: &mut TestAppContext, method: &str) {
    cx.update(record_accessibility);
    let h = harness(cx);
    h.ready(cx, method);
    h.sim
        .click(cx, format!("profile-workspace.{LAUNCHER_ACTION}"));
    h.idle(cx);

    let fact_rows = h.view.read_with(cx, |view, _| {
        let model = view.launcher_model().expect("launcher model");
        let context = model.context().expect("export context");
        let icon = if context.icon_path.trim().is_empty() {
            "Use the launcher icon field from the current profile".to_owned()
        } else {
            context.icon_path.clone()
        };
        std::iter::once(("Launcher Icon".to_owned(), icon))
            .chain(context.facts.iter().cloned())
            .collect::<Vec<_>>()
    });
    let mut vcx = VisualTestContext::from_window(h.sim.window(), cx);
    let (update, keys) = fresh_a11y_tree(&mut vcx);
    for (label, value) in fact_rows {
        let key = format!("launcher.fact.{label}");
        let node = recorded_node(&update, &keys, &key);
        assert_eq!(node.role(), Role::Label, "{key}");
        assert_eq!(
            node.value(),
            Some(format!("{label}: {}", one_line(&value, 240)).as_str()),
            "{key} exposes the exact visible fact"
        );
    }
}

/// Classic: modals.a11y.test.tsx › LauncherPreviewModal accessibility › has no axe violations
/// when open.
///
/// With the preview open over the export dialog, the recorded tree passes the audit (every
/// interactive node named, every dialog named and modal) and holds a named modal dialog whose
/// Copy, Save and Close buttons carry their names.
#[gpui::test]
fn the_launcher_preview_modal_passes_the_accessibility_audit(cx: &mut TestAppContext) {
    cx.update(record_accessibility);
    let h = harness(cx);
    h.ready(cx, "proton_run");
    h.sim
        .click(cx, format!("profile-workspace.{LAUNCHER_ACTION}"));
    h.idle(cx);
    let prefix = h.dialog_prefix(cx);
    h.sim.click(cx, format!("{prefix}{PREVIEW}"));
    h.settle(cx, |view, _| {
        view.launcher_model().is_some_and(|m| m.preview().is_some())
    });
    assert_eq!(h.depth(cx), 2, "the preview opens over the dialog");

    let mut vcx = VisualTestContext::from_window(h.sim.window(), cx);
    let report = a11y_audit(&mut vcx, None);
    assert!(report.dialogs >= 2, "both dialogs are checked: {report:?}");
    assert!(
        report.interactive > 0,
        "the audit saw no control: {report:?}"
    );
    report.assert_clean();

    let preview = h
        .view
        .read_with(cx, |view, _| {
            view.launcher_model()
                .expect("launcher model")
                .preview()
                .cloned()
        })
        .expect("launcher preview");
    let (update, keys) = fresh_a11y_tree(&mut vcx);

    for (key, title, contents) in [
        (
            "launcher.preview.script",
            "Launcher Script",
            &preview.script,
        ),
        (
            "launcher.preview.desktop",
            "Desktop Entry",
            &preview.desktop_entry,
        ),
    ] {
        let block = recorded_node(&update, &keys, key);
        assert_eq!(block.role(), Role::Group, "{key}");
        assert_eq!(block.label(), Some(title), "{key}");
        for (index, line) in contents
            .lines()
            .enumerate()
            .filter(|(_, line)| !line.trim().is_empty())
        {
            let line_key = format!("{key}.{index}");
            let node = recorded_node(&update, &keys, &line_key);
            assert_eq!(node.role(), Role::Label, "{line_key}");
            assert_eq!(node.value(), Some(line), "{line_key}");
            assert!(
                block.children().contains(&recorded_id(&keys, &line_key)),
                "{line_key} is a direct child of {key}"
            );
        }
    }

    let dialogs: Vec<_> = update
        .nodes
        .iter()
        .map(|(_, node)| node)
        .filter(|node| node.role() == Role::Dialog)
        .collect();
    assert!(
        dialogs.iter().all(|node| node.is_modal()
            && node.label().is_some_and(|name| !name.trim().is_empty())),
        "every dialog is named and modal"
    );
    let buttons: Vec<&str> = update
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Button)
        .filter_map(|(_, node)| node.label())
        .collect();
    for name in [
        "Copy Script",
        "Copy Desktop Entry",
        "Save Script\u{2026}",
        "Save Desktop Entry\u{2026}",
        "Close",
    ] {
        assert!(
            buttons.contains(&name),
            "a button named {name:?}: {buttons:?}"
        );
    }
}
