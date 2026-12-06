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

fn load(load: u64, name: Option<&str>) -> E {
    E::Load {
        load,
        profile: "Game".into(),
        name: name.map(Into::into),
    }
}

fn loaded(load: u64, name: Option<&str>, context: ExportContext) -> I {
    I::Loaded {
        load,
        name: name.map(Into::into),
        result: Ok(Some(context)),
    }
}

fn opened(status: LauncherStatus) -> Script<LauncherExportModel> {
    Script::new(LauncherExportModel::new())
        .step(I::Open("Game".into()), [load(1, None)])
        .assert_state(|vm| assert!(vm.is_loading()))
        .step(loaded(1, None, context(true, status)), [])
}

const SCRIPT_BODY: &str = "#!/usr/bin/env bash\n\nexit 0\n";
const SCRIPT_PREVIEW: &str = "# Save this file to: /home/user/elden-ring-trainer.sh\n\
    # Make executable: chmod +x /home/user/elden-ring-trainer.sh\n\n\
    #!/usr/bin/env bash\n\nexit 0\n";

fn preview() -> Preview {
    Preview {
        display_name: "Elden Ring - Trainer".into(),
        slug: "elden-ring".into(),
        script: SCRIPT_PREVIEW.into(),
        script_body: SCRIPT_BODY.into(),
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
        .step(I::NameChanged("Elden".into()), [load(2, Some("Elden"))])
        .step(I::NameChanged("Elden R".into()), [load(3, Some("Elden R"))])
        // The older answer is dropped.
        .step(
            loaded(2, Some("Elden"), context(true, status(true, true, false))),
            [],
        )
        .assert_state(|vm| assert!(!vm.can_delete()))
        .step(
            loaded(3, Some("Elden R"), context(true, status(true, true, false))),
            [],
        )
        .assert_state(|vm| assert!(vm.can_delete()))
        // A repeated answer of an older load is dropped too.
        .step(
            I::Loaded {
                load: 2,
                name: Some("Elden R".into()),
                result: Ok(None),
            },
            [],
        )
        .assert_state(|vm| assert!(!vm.unsupported()))
        .step(I::Reset, [load(4, Some("Elden Ring"))])
        .assert_state(|vm| assert_eq!(vm.name(), "Elden Ring"));
}

#[test]
fn native_profiles_are_unsupported_and_missing_inputs_block_export() {
    let _ = Script::new(LauncherExportModel::new())
        .step(I::Open("Game".into()), [load(1, None)])
        .step(
            I::Loaded {
                load: 1,
                name: None,
                result: Ok(None),
            },
            [],
        )
        .assert_state(|vm| assert!(vm.unsupported() && !vm.can_export()))
        .step(I::Export, [])
        .step(I::Open("Game".into()), [load(2, None)])
        .step(
            loaded(2, None, context(false, status(false, false, false))),
            [],
        )
        .step(I::Export, [])
        .step(I::Preview, [])
        .step(I::NameChanged("  ".into()), [load(3, Some("  "))])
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
            [load(2, Some("Elden Ring"))],
        )
        .assert_state(|vm| {
            assert_eq!(vm.message(), Some("Launcher export completed."));
            assert_eq!(vm.result(), Some(&exported));
            assert_eq!(vm.notice().unwrap().title, "Exported Elden Ring - Trainer");
        })
        // Export waits for the refreshed status.
        .step(I::Export, [])
        .step(
            loaded(
                2,
                Some("Elden Ring"),
                context(true, status(true, true, false)),
            ),
            [],
        )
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
            [load(3, Some("Elden Ring"))],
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
                text: SCRIPT_PREVIEW.into(),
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
        .step(
            I::Save(PreviewFile::Script),
            [E::ChooseSave {
                file: PreviewFile::Script,
                suggested_name: "elden-ring-trainer.sh".into(),
            }],
        )
        .step(
            I::SaveChosen(Some(("/out/trainer.sh".into(), false))),
            [E::WriteFile {
                file: PreviewFile::Script,
                path: "/out/trainer.sh".into(),
                contents: SCRIPT_BODY.into(),
                replace: false,
            }],
        )
        .step(I::Saved(Ok("/out/trainer.sh".into())), [])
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
                slug: "elden-ring".into(),
            }],
        )
        .step(
            I::Deleted(Ok(Deleted {
                deleted_any: true,
                kept: 1,
            })),
            [load(2, Some("Elden Ring"))],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.message(),
                Some("Launcher deleted. 1 file was kept because CrossHook did not write it.")
            );
        })
        .step(
            loaded(
                2,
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
                slug: "elden-ring".into(),
            }],
        )
        .step(
            I::Deleted(Ok(Deleted {
                deleted_any: false,
                kept: 2,
            })),
            [load(2, Some("Elden Ring"))],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.error(),
                Some("Launcher was not deleted. 2 files were kept because CrossHook did not write them.")
            );
        });
}

#[test]
fn delete_targets_the_launcher_shown_for_the_typed_name() {
    let mut typed = status(true, true, false);
    typed.slug = "typed-name".into();
    let _ = opened(status(false, false, false))
        .step(
            I::NameChanged("Typed Name".into()),
            [load(2, Some("Typed Name"))],
        )
        .step(loaded(2, Some("Typed Name"), context(true, typed)), [])
        .step(I::RequestDelete, [])
        .step(
            I::AnswerDelete(true),
            [E::Delete {
                slug: "typed-name".into(),
            }],
        );
}

#[test]
fn a_failed_load_drops_the_status_of_the_previous_name() {
    let _ = opened(status(true, true, false))
        .step(I::NameChanged("Other".into()), [load(2, Some("Other"))])
        .step(
            I::Loaded {
                load: 2,
                name: Some("Other".into()),
                result: Err(ServiceError::new(
                    ServiceErrorKind::Io,
                    "Could not read the launcher files.",
                )),
            },
            [],
        )
        .assert_state(|vm| {
            assert!(vm.context().is_none());
            assert!(!vm.can_export() && !vm.can_delete());
            assert_eq!(
                vm.error(),
                Some("Failed to check launcher status: Could not read the launcher files.")
            );
        });
}

#[test]
fn nothing_runs_on_the_previous_name_while_the_new_one_loads() {
    let _ = opened(status(true, true, false))
        .assert_state(|vm| assert!(vm.can_delete() && vm.can_export()))
        .step(I::NameChanged("B".into()), [load(2, Some("B"))])
        .assert_state(|vm| assert!(!vm.can_delete() && !vm.can_export()))
        .step(I::RequestDelete, [])
        .step(I::Export, [])
        .step(I::Preview, [])
        .assert_state(|vm| assert!(vm.confirm().is_none() && vm.busy().is_none()))
        .step(
            loaded(2, Some("B"), context(true, status(false, false, false))),
            [],
        )
        .assert_state(|vm| assert!(vm.can_export() && !vm.can_delete()));
}
