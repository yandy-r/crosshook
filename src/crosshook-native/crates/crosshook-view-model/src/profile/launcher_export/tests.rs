use super::*;
use crate::testing::Script;

use LauncherExportEffect as E;
use LauncherExportIntent as I;

fn status(script: bool, desktop: bool, stale: bool) -> LauncherStatus {
    LauncherStatus {
        slug: "elden-ring".into(),
        script_exists: script,
        desktop_entry_exists: desktop,
        is_stale: stale,
    }
}

fn context(can_export: bool, status: LauncherStatus) -> ExportContext {
    ExportContext {
        default_name: "Elden Ring".into(),
        icon_path: String::new(),
        facts: vec![("Trainer Path".into(), "/t.exe".into())],
        can_export,
        status,
    }
}

fn load(name: Option<&str>) -> E {
    E::Load {
        profile: "Game".into(),
        name: name.map(Into::into),
    }
}

fn loaded(name: Option<&str>, context: ExportContext) -> I {
    I::Loaded {
        profile: "Game".into(),
        name: name.map(Into::into),
        result: Ok(Some(context)),
    }
}

fn opened(status: LauncherStatus) -> Script<LauncherExportModel> {
    Script::new(LauncherExportModel::new())
        .step(I::Open("Game".into()), [load(None)])
        .assert_state(|vm| assert!(vm.is_loading()))
        .step(loaded(None, context(true, status)), [])
}

fn preview() -> Preview {
    Preview {
        display_name: "Elden Ring - Trainer".into(),
        slug: "elden-ring".into(),
        script: "#!/bin/bash\n".into(),
        desktop_entry: "[Desktop Entry]\n".into(),
    }
}

#[test]
fn status_labels_follow_classic() {
    assert_eq!(status(true, true, true).kind(), StatusKind::Stale);
    assert_eq!(status(true, true, false).kind(), StatusKind::Exported);
    assert_eq!(status(false, false, false).kind(), StatusKind::NotExported);
    assert_eq!(status(true, false, false).kind(), StatusKind::Partial);
    assert_eq!(StatusKind::NotExported.label(), "Not Exported");
}

#[test]
fn open_takes_the_default_name_and_edits_reload_only_their_own_answer() {
    let _ = opened(status(false, false, false))
        .assert_state(|vm| {
            assert_eq!(vm.name(), "Elden Ring");
            assert!(vm.can_export());
            assert!(!vm.can_delete());
        })
        .step(I::NameChanged("Elden".into()), [load(Some("Elden"))])
        .step(I::NameChanged("Elden R".into()), [load(Some("Elden R"))])
        // The older answer is dropped.
        .step(
            loaded(Some("Elden"), context(true, status(true, true, false))),
            [],
        )
        .assert_state(|vm| assert!(!vm.can_delete()))
        .step(
            loaded(Some("Elden R"), context(true, status(true, true, false))),
            [],
        )
        .assert_state(|vm| assert!(vm.can_delete()))
        // Another profile's answer is dropped too.
        .step(
            I::Loaded {
                profile: "Other".into(),
                name: Some("Elden R".into()),
                result: Ok(None),
            },
            [],
        )
        .assert_state(|vm| assert!(!vm.unsupported()))
        .step(I::Reset, [load(Some("Elden Ring"))])
        .assert_state(|vm| assert_eq!(vm.name(), "Elden Ring"));
}

#[test]
fn native_profiles_are_unsupported_and_missing_inputs_block_export() {
    let _ = Script::new(LauncherExportModel::new())
        .step(I::Open("Game".into()), [load(None)])
        .step(
            I::Loaded {
                profile: "Game".into(),
                name: None,
                result: Ok(None),
            },
            [],
        )
        .assert_state(|vm| assert!(vm.unsupported() && !vm.can_export()))
        .step(I::Export, [])
        .step(I::Open("Game".into()), [load(None)])
        .step(
            loaded(None, context(false, status(false, false, false))),
            [],
        )
        .step(I::Export, [])
        .step(I::Preview, [])
        .step(I::NameChanged("  ".into()), [load(Some("  "))])
        .assert_state(|vm| assert!(!vm.can_export()));
}

#[test]
fn export_reports_and_refreshes_the_status() {
    let exported = Exported {
        display_name: "Elden Ring - Trainer".into(),
        slug: "elden-ring".into(),
        script: "$HOME/a.sh".into(),
        desktop_entry: "$HOME/a.desktop".into(),
    };
    let _ = opened(status(true, true, true))
        .step(
            I::Export,
            [E::Export {
                profile: "Game".into(),
                name: "Elden Ring".into(),
            }],
        )
        .step(I::Export, [])
        .step(
            I::Exported(Ok(exported.clone())),
            [load(Some("Elden Ring"))],
        )
        .assert_state(|vm| {
            assert_eq!(vm.message(), Some("Launcher export completed."));
            assert_eq!(vm.result(), Some(&exported));
            assert_eq!(vm.notice().unwrap().title, "Exported Elden Ring - Trainer");
        })
        .step(
            I::Export,
            [E::Export {
                profile: "Game".into(),
                name: "Elden Ring".into(),
            }],
        )
        .step(
            I::Exported(Err(ServiceError::validation(
                "request",
                "External launcher export requires a trainer path.",
            ))),
            [load(Some("Elden Ring"))],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.error(),
                Some("External launcher export requires a trainer path.")
            );
            assert!(vm.result().is_none());
        });
}

#[test]
fn preview_copies_and_saves_each_file() {
    let _ = opened(status(false, false, false))
        .step(
            I::Preview,
            [E::Preview {
                profile: "Game".into(),
                name: "Elden Ring".into(),
            }],
        )
        .step(I::Previewed(Ok(preview())), [])
        .step(
            I::Copy(PreviewFile::Script),
            [E::Copy {
                file: PreviewFile::Script,
                text: "#!/bin/bash\n".into(),
            }],
        )
        .step(
            I::Save(PreviewFile::DesktopEntry),
            [E::ChooseSave {
                file: PreviewFile::DesktopEntry,
                suggested_name: "crosshook-elden-ring-trainer.desktop".into(),
            }],
        )
        // One save at a time, and the preview stays open while it runs.
        .step(I::Save(PreviewFile::Script), [])
        .step(I::ClosePreview, [])
        .assert_state(|vm| assert!(vm.preview().is_some()))
        .step(
            I::SaveChosen(Some(("/out/x.desktop".into(), true))),
            [E::WriteFile {
                file: PreviewFile::DesktopEntry,
                path: "/out/x.desktop".into(),
                contents: "[Desktop Entry]\n".into(),
                replace: true,
            }],
        )
        .step(I::Saved(Ok("/out/x.desktop".into())), [])
        .assert_state(|vm| {
            let notice = vm.notice().unwrap();
            assert_eq!(notice.title, "Desktop entry saved");
            assert_eq!(notice.body.as_deref(), Some("Saved as x.desktop."));
            assert!(vm.busy().is_none());
        })
        .step(
            I::Save(PreviewFile::Script),
            [E::ChooseSave {
                file: PreviewFile::Script,
                suggested_name: "elden-ring-trainer.sh".into(),
            }],
        )
        // A cancelled dialog writes nothing.
        .step(I::SaveChosen(None), [])
        .assert_state(|vm| assert!(vm.busy().is_none()))
        .step(I::ClosePreview, [])
        .assert_state(|vm| assert!(vm.preview().is_none()))
        .step(I::Copy(PreviewFile::Script), []);
}

#[test]
fn delete_needs_the_confirm_and_reports_kept_files() {
    let _ = opened(status(true, true, false))
        .step(I::RequestDelete, [])
        .assert_state(|vm| assert!(vm.confirm().is_some()))
        .step(I::Export, [])
        .step(I::AnswerDelete(false), [])
        .assert_state(|vm| assert!(vm.confirm().is_none()))
        .step(I::AnswerDelete(true), [])
        .step(I::RequestDelete, [])
        .step(
            I::AnswerDelete(true),
            [E::Delete {
                profile: "Game".into(),
            }],
        )
        .step(
            I::Deleted(Ok(Deleted {
                deleted_any: true,
                kept: 1,
            })),
            [load(Some("Elden Ring"))],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.message(),
                Some("Launcher deleted. 1 file was kept because CrossHook did not write it.")
            );
        })
        .step(
            loaded(
                Some("Elden Ring"),
                context(true, status(false, false, false)),
            ),
            [],
        )
        .step(I::RequestDelete, [])
        .assert_state(|vm| assert!(vm.confirm().is_none(), "nothing left to delete"));
}

#[test]
fn delete_that_removed_nothing_is_an_error_when_files_were_kept() {
    let _ = opened(status(true, false, false))
        .step(I::RequestDelete, [])
        .step(
            I::AnswerDelete(true),
            [E::Delete {
                profile: "Game".into(),
            }],
        )
        .step(
            I::Deleted(Ok(Deleted {
                deleted_any: false,
                kept: 2,
            })),
            [load(Some("Elden Ring"))],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.error(),
                Some("Launcher was not deleted. 2 files were kept because CrossHook did not write them.")
            );
        });
}
