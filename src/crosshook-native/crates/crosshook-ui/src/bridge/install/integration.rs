// Blocking fixture I/O is intentional on this worker test thread (the same
// allowance as the other bridge fixture suites); no UI thread runs here.
#![allow(clippy::disallowed_methods)]

//! Real-service Run EXE/MSI checks over a fake `proton` shell script. No
//! Windows runtime, display, sleeps or polling is involved.

use std::os::unix::fs::PermissionsExt as _;

use crosshook_view_model::install::RunExecutableForm;
use tempfile::TempDir;

use super::{AppInstall, RunExecutablePort, RunUpdate};
use crate::bridge::call::EventSource as _;
use crate::testing::{fixture_app, fixture_session};

#[test]
fn instant_true_false_runs_finish_after_their_logs() {
    for (name, code) in [("true", 0), ("false", 1)] {
        run_instant(name, code);
    }
}

fn run_instant(name: &str, code: i32) {
    let fixture = fixture_app().expect("fixture app");
    let session = fixture_session(&fixture);
    let port = AppInstall::new(&session);
    let files = InstantFiles::new(code);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime");
    let started = runtime
        .block_on(port.start(files.form()))
        .unwrap_or_else(|error| panic!("{name} run starts: {error:?}"));
    let result = started.result;
    let mut feed = started.feed;
    let mut updates = Vec::new();
    runtime.block_on(async {
        while let Some(update) = feed.next().await {
            updates.push(update);
        }
    });

    assert!(updates.iter().all(|update| {
        let run_id = match update {
            RunUpdate::Log { run_id, .. } | RunUpdate::Finished { run_id, .. } => run_id,
        };
        run_id == &result.run_id
    }));
    let terminal: Vec<_> = updates
        .iter()
        .filter(|update| matches!(update, RunUpdate::Finished { .. }))
        .collect();
    assert_eq!(terminal.len(), 1, "{name}: exactly one Finished");
    assert!(matches!(
        updates.last(),
        Some(RunUpdate::Finished {
            completion: Some(done),
            ..
        }) if done.code == Some(code) && done.signal.is_none()
    ));
    assert!(updates.iter().any(|update| matches!(
        update,
        RunUpdate::Log {
            update: crate::bridge::LogUpdate::Lines(lines),
            ..
        } if lines.iter().any(|line| line == "before-exit")
    )));
    let finished = updates
        .iter()
        .position(|update| matches!(update, RunUpdate::Finished { .. }))
        .expect("Finished position");
    assert!(
        updates[..finished]
            .iter()
            .all(|update| matches!(update, RunUpdate::Log { .. })),
        "{name}: every log precedes Finished"
    );
    assert!(
        !std::path::Path::new(&result.resolved_prefix_path).exists(),
        "{name}: the throwaway prefix is removed before Finished"
    );
}

struct InstantFiles {
    _root: TempDir,
    exe: std::path::PathBuf,
    proton: std::path::PathBuf,
}

impl InstantFiles {
    fn new(code: i32) -> Self {
        let root = tempfile::tempdir().expect("instant run root");
        let exe = root.path().join("Setup.exe");
        std::fs::write(&exe, b"MZ").expect("fixture executable");
        let proton = root.path().join("proton");
        std::fs::write(
            &proton,
            format!("#!/bin/sh\necho before-exit\nexit {code}\n"),
        )
        .expect("fake Proton");
        std::fs::set_permissions(&proton, std::fs::Permissions::from_mode(0o755))
            .expect("fake Proton is executable");
        Self {
            _root: root,
            exe,
            proton,
        }
    }

    fn form(&self) -> RunExecutableForm {
        RunExecutableForm {
            executable_path: self.exe.display().to_string(),
            proton_path: self.proton.display().to_string(),
            ..RunExecutableForm::default()
        }
    }
}
