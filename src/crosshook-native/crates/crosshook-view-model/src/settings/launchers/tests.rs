use super::*;
use crate::testing::Script;

fn row(slug: &str, is_stale: bool) -> LauncherRow {
    LauncherRow {
        slug: slug.into(),
        display_name: format!("{slug} - Trainer"),
        script: Some(format!(
            "~/.local/share/crosshook/launchers/{slug}-trainer.sh"
        )),
        desktop_entry: None,
        is_stale,
    }
}

fn listed() -> Script<LaunchersModel> {
    Script::new(LaunchersModel::new())
        .step(LaunchersIntent::Mount, [LaunchersEffect::List])
        .step(LaunchersIntent::Mount, [])
        .step(
            LaunchersIntent::Listed(Ok(vec![row("a", true), row("b", false), row("c", true)])),
            [],
        )
}

fn io(message: &str) -> ServiceError {
    ServiceError::new(ServiceErrorKind::Io, message)
}

#[test]
fn mount_lists_once_and_refresh_lists_again() {
    let _ = listed()
        .assert_state(|vm| {
            assert_eq!(vm.phase(), ListPhase::Ready);
            assert_eq!(vm.rows().len(), 3);
            assert_eq!(vm.stale_count(), 2);
        })
        .step(LaunchersIntent::Refresh, [LaunchersEffect::List])
        .assert_state(|vm| assert!(vm.is_listing()))
        // A second refresh while one runs is ignored.
        .step(LaunchersIntent::Refresh, [])
        .step(LaunchersIntent::Listed(Err(io("could not list"))), [])
        .assert_state(|vm| {
            // A failed listing keeps the last rows and shows the error.
            assert_eq!(vm.rows().len(), 3);
            assert_eq!(vm.error(), Some("could not list"));
        })
        // An answer nobody waits for is ignored.
        .step(LaunchersIntent::Listed(Ok(Vec::new())), [])
        .assert_state(|vm| assert_eq!(vm.rows().len(), 3))
        // A good listing clears the listing error (Classic).
        .step(LaunchersIntent::Refresh, [LaunchersEffect::List])
        .step(LaunchersIntent::Listed(Ok(vec![row("a", true)])), [])
        .assert_state(|vm| assert_eq!(vm.error(), None));
}

#[test]
fn nothing_starts_while_a_listing_is_in_flight() {
    // A listing taken before a change must not land after it.
    let _ = listed()
        .step(LaunchersIntent::Refresh, [LaunchersEffect::List])
        .step(LaunchersIntent::Reexport("a".into()), [])
        .step(LaunchersIntent::ReexportStale, [])
        .step(LaunchersIntent::RequestDelete("b".into()), [])
        .step(LaunchersIntent::RequestDeleteAll, [])
        .assert_state(|vm| {
            assert!(!vm.idle());
            assert!(vm.confirm().is_none());
        });
}

#[test]
fn only_stale_rows_re_export_and_the_list_refreshes_after() {
    let _ = listed()
        .step(LaunchersIntent::Reexport("b".into()), [])
        .step(
            LaunchersIntent::Reexport("a".into()),
            [LaunchersEffect::Reexport(vec!["a".into()])],
        )
        .assert_state(|vm| {
            assert_eq!(vm.busy_on("a"), Some(OpKind::Reexport));
            assert_eq!(vm.busy_on("c"), None);
        })
        // Nothing else starts while it runs.
        .step(LaunchersIntent::ReexportStale, [])
        .step(LaunchersIntent::RequestDelete("b".into()), [])
        .step(LaunchersIntent::Refresh, [])
        .step(
            LaunchersIntent::Finished(BatchReport {
                done: vec!["a".into()],
                ..BatchReport::default()
            }),
            [LaunchersEffect::List],
        )
        .assert_state(|vm| {
            assert!(vm.busy().is_none());
            let notice = vm.notice().expect("notice");
            assert_eq!(notice.title, "1 launcher re-exported");
            assert!(!notice.failed);
        });
}

#[test]
fn re_export_stale_sends_every_stale_slug_and_reports_failures() {
    let _ = listed()
        .step(
            LaunchersIntent::ReexportStale,
            [LaunchersEffect::Reexport(vec!["a".into(), "c".into()])],
        )
        .step(
            LaunchersIntent::Finished(BatchReport {
                done: vec!["a".into()],
                failed: vec![(
                    "c".into(),
                    ServiceError::new(ServiceErrorKind::NotFound, "No profile owns it."),
                )],
                kept_files: 0,
            }),
            [LaunchersEffect::List],
        )
        .assert_state(|vm| {
            assert_eq!(vm.error(), Some("c: No profile owns it."));
        })
        // The batch failure survives the relisting that follows it.
        .step(LaunchersIntent::Listed(Ok(vec![row("c", true)])), [])
        .assert_state(|vm| {
            assert_eq!(vm.error(), Some("c: No profile owns it."));
            let notice = vm.notice().expect("notice");
            assert_eq!(notice.title, "1 launcher re-exported");
            assert_eq!(notice.body.as_deref(), Some("1 launcher failed."));
            assert!(notice.failed);
        });
}

#[test]
fn delete_waits_for_the_confirm_and_cancel_deletes_nothing() {
    let _ = listed()
        .step(LaunchersIntent::RequestDelete("b".into()), [])
        .assert_state(|vm| {
            let confirm = vm.confirm().expect("confirm");
            assert_eq!(
                confirm.targets,
                [("b".to_owned(), "b - Trainer".to_owned())]
            );
        })
        // Nothing else starts under the dialog.
        .step(LaunchersIntent::Reexport("a".into()), [])
        .step(LaunchersIntent::AnswerDelete(false), [])
        .assert_state(|vm| {
            assert!(vm.confirm().is_none());
            assert!(vm.busy().is_none());
        })
        // A late answer without a dialog is ignored.
        .step(LaunchersIntent::AnswerDelete(true), [])
        .step(LaunchersIntent::RequestDelete("b".into()), [])
        .step(
            LaunchersIntent::AnswerDelete(true),
            [LaunchersEffect::Delete(vec!["b".into()])],
        )
        .assert_state(|vm| assert_eq!(vm.busy_on("b"), Some(OpKind::Delete)))
        .step(
            LaunchersIntent::Finished(BatchReport {
                done: vec!["b".into()],
                failed: Vec::new(),
                kept_files: 1,
            }),
            [LaunchersEffect::List],
        )
        .assert_state(|vm| {
            let notice = vm.notice().expect("notice");
            assert_eq!(notice.title, "1 launcher deleted");
            assert_eq!(
                notice.body.as_deref(),
                Some("1 file was kept because CrossHook did not write it.")
            );
        });
}

#[test]
fn delete_all_confirms_every_listed_launcher_and_each_request_gets_a_new_seq() {
    let script = listed()
        .step(LaunchersIntent::RequestDeleteAll, [])
        .assert_state(|vm| {
            let confirm = vm.confirm().expect("confirm");
            assert_eq!(confirm.targets.len(), 3);
        });
    let first = script.into_inner();
    let first_seq = first.confirm().expect("confirm").seq;
    let _ = Script::new(first)
        .step(LaunchersIntent::AnswerDelete(false), [])
        .step(LaunchersIntent::RequestDeleteAll, [])
        .assert_state(|vm| assert!(vm.confirm().expect("confirm").seq > first_seq))
        .step(
            LaunchersIntent::AnswerDelete(true),
            [LaunchersEffect::Delete(vec![
                "a".into(),
                "b".into(),
                "c".into(),
            ])],
        )
        .step(
            LaunchersIntent::Finished(BatchReport {
                done: Vec::new(),
                failed: vec![("a".into(), io("x")), ("b".into(), io("y"))],
                kept_files: 0,
            }),
            [LaunchersEffect::List],
        )
        .assert_state(|vm| {
            assert_eq!(vm.error(), Some("a: x (1 more failed.)"));
            assert_eq!(
                vm.notice().expect("notice").title,
                "Could not delete 2 launchers"
            );
        });
}

#[test]
fn empty_lists_start_nothing() {
    let _ = Script::new(LaunchersModel::new())
        .step(LaunchersIntent::Mount, [LaunchersEffect::List])
        .step(LaunchersIntent::Listed(Ok(Vec::new())), [])
        .step(LaunchersIntent::ReexportStale, [])
        .step(LaunchersIntent::RequestDeleteAll, [])
        .step(LaunchersIntent::RequestDelete("missing".into()), [])
        .assert_state(|vm| assert!(vm.confirm().is_none()))
        // A report with no running batch is ignored.
        .step(LaunchersIntent::Finished(BatchReport::default()), []);
}
