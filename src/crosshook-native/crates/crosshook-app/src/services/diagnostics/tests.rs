//! Tests for diagnostic export: file list, attachment validation, redaction.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use crosshook_core::metadata::MetadataStore;
use crosshook_core::profile::ProfileStore;
use crosshook_core::settings::{RecentFilesStore, SettingsStore};
use tempfile::tempdir;

use super::{DiagnosticAttachment, DiagnosticsRequest, DiagnosticsService, ExportFile};
use crate::crash_log::CrashLogDir;
use crate::AppErrorKind;

fn service(root: &Path) -> DiagnosticsService {
    DiagnosticsService::new(
        ProfileStore::with_base_path(root.join("profiles")),
        SettingsStore::with_base_path(root.join("settings")),
        RecentFilesStore::with_path(root.join("data").join("recent.toml")),
        MetadataStore::disabled(),
    )
    // Never the machine's real crash logs.
    .with_crash_log_dir(CrashLogDir::at(root.join("crashes")))
}

/// Returns `(path-within-bundle, contents)` for every archive entry.
fn archive_entries(archive: &Path) -> Vec<(String, Vec<u8>)> {
    let decoder = flate2::read::GzDecoder::new(File::open(archive).unwrap());
    let mut archive = tar::Archive::new(decoder);
    archive
        .entries()
        .unwrap()
        .map(|entry| {
            let mut entry = entry.unwrap();
            let path = entry.path().unwrap().to_string_lossy().into_owned();
            // Strip the `crosshook-diagnostics-<timestamp>/` prefix.
            let relative = path.split_once('/').map(|(_, rest)| rest.to_string());
            let mut contents = Vec::new();
            entry.read_to_end(&mut contents).unwrap();
            (relative.unwrap_or(path), contents)
        })
        .collect()
}

#[tokio::test]
async fn export_writes_expected_files_and_attachments() {
    let temp = tempdir().unwrap();
    let output = temp.path().join("out");
    // Treat the tempdir as `$HOME` so the display path must be redacted.
    let result = service(temp.path())
        .with_display_home(temp.path().to_path_buf())
        .export(DiagnosticsRequest {
            output_file: None,
            redact_paths: true,
            output_dir: Some(output.clone()),
            attachments: vec![
                DiagnosticAttachment {
                    name: "ui.log".to_string(),
                    contents: b"opened /home/someone/game.exe".to_vec(),
                },
                DiagnosticAttachment {
                    name: "crash.bin".to_string(),
                    contents: vec![0xff, 0xfe, 0x00],
                },
            ],
        })
        .await
        .unwrap();

    assert!(result.archive_path.starts_with(&output));
    assert!(result.archive_path.exists());
    let temp_text = temp.path().display().to_string();
    assert!(
        result.display_path.starts_with("$HOME/out/"),
        "{}",
        result.display_path
    );
    assert!(!result.display_path.contains(&temp_text));

    let entries = archive_entries(&result.archive_path);
    let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
    for expected in [
        "system-info.txt",
        "crosshook-info.txt",
        "health-summary.json",
        "metadata-status.json",
        "steam-diagnostics.txt",
        "proton-installs.json",
        "settings.toml",
        "app/ui.log",
        "app/crash.bin",
    ] {
        assert!(names.contains(&expected), "missing {expected}: {names:?}");
    }
    let content = |name: &str| {
        entries
            .iter()
            .find(|(entry, _)| entry == name)
            .map(|(_, contents)| contents.clone())
            .unwrap()
    };
    assert_eq!(content("app/ui.log"), b"opened $HOME/game.exe");
    assert_eq!(content("app/crash.bin"), vec![0xff, 0xfe, 0x00]);
}

#[tokio::test]
async fn export_keeps_attachment_text_without_redaction() {
    let temp = tempdir().unwrap();
    let result = service(temp.path())
        .export(DiagnosticsRequest {
            output_file: None,
            redact_paths: false,
            output_dir: Some(temp.path().join("out")),
            attachments: vec![DiagnosticAttachment {
                name: "ui.log".to_string(),
                contents: b"/home/someone/game.exe".to_vec(),
            }],
        })
        .await
        .unwrap();
    let entries = archive_entries(&result.archive_path);
    let (_, contents) = entries
        .iter()
        .find(|(name, _)| name == "app/ui.log")
        .unwrap();
    assert_eq!(contents, b"/home/someone/game.exe");
}

#[tokio::test]
async fn export_rejects_unsafe_attachment_names_without_writing() {
    for name in ["", ".", "..", "../x", "a/b", "a\\b", "nul\0"] {
        let temp = tempdir().unwrap();
        let output = temp.path().join("out");
        let error = service(temp.path())
            .export(DiagnosticsRequest {
                output_file: None,
                redact_paths: false,
                output_dir: Some(output.clone()),
                attachments: vec![DiagnosticAttachment {
                    name: name.to_string(),
                    contents: Vec::new(),
                }],
            })
            .await
            .unwrap_err();
        assert_eq!(
            error.kind(),
            AppErrorKind::Validation {
                field: "attachments"
            },
            "{name:?}"
        );
        assert!(!output.exists(), "{name:?} must not write anything");
    }
}

#[tokio::test]
async fn metadata_status_reports_the_store_health_unchanged() {
    let root = tempdir().unwrap();
    let status = service(root.path()).metadata_status().await.unwrap();
    assert_eq!(
        serde_json::to_value(status).unwrap(),
        serde_json::json!({
            "state": "disabled",
            "reason": "metadata store unavailable",
        }),
        "a disabled store preserves the exact disabled IPC shape"
    );
}

#[tokio::test]
async fn metadata_status_reports_ok_for_a_live_sqlite_store() {
    let root = tempdir().unwrap();
    let dir = root.path();
    let metadata = MetadataStore::with_path(&dir.join("metadata.db")).unwrap();
    let svc = DiagnosticsService::new(
        ProfileStore::with_base_path(dir.join("profiles")),
        SettingsStore::with_base_path(dir.join("settings")),
        RecentFilesStore::with_path(dir.join("data").join("recent.toml")),
        metadata,
    );
    let status = svc.metadata_status().await.unwrap();
    assert_eq!(
        serde_json::to_value(status).unwrap(),
        serde_json::json!({ "state": "ok" }),
        "a live SQLite store reports the exact ok IPC shape via the blocking pool"
    );
}

#[tokio::test]
async fn metadata_status_reports_newer_schema_shape() {
    let root = tempdir().unwrap();
    let dir = root.path();
    let db_path = dir.join("metadata.db");
    let conn = rusqlite::Connection::open(&db_path).unwrap();
    conn.pragma_update(None, "user_version", 999_u32).unwrap();
    drop(conn);

    let metadata = MetadataStore::with_path(&db_path).unwrap();
    let expected = metadata.status();
    let svc = DiagnosticsService::new(
        ProfileStore::with_base_path(dir.join("profiles")),
        SettingsStore::with_base_path(dir.join("settings")),
        RecentFilesStore::with_path(dir.join("data").join("recent.toml")),
        metadata,
    );
    let status = svc.metadata_status().await.unwrap();
    assert_eq!(status, expected);
    let json = serde_json::to_value(status).unwrap();
    assert_eq!(json["state"], "newer_schema");
    assert_eq!(json["found"], 999);
    assert!(
        json["supported"].as_u64().is_some_and(|v| v > 0 && v < 999),
        "supported schema version must be populated"
    );
    assert_eq!(json.as_object().unwrap().len(), 3);
}

#[tokio::test]
async fn export_includes_crash_renderer_and_ui_log_sections_with_paths_sanitized() {
    let temp = tempdir().unwrap();
    let crashes = CrashLogDir::at(temp.path().join("crashes"));
    let at = chrono::Utc::now();
    crashes
        .write("panicked at /home/someone/src/main.rs:1:1", at)
        .unwrap();
    let result = service(temp.path())
        .export(DiagnosticsRequest {
            output_file: None,
            redact_paths: true,
            output_dir: Some(temp.path().join("out")),
            attachments: vec![
                DiagnosticAttachment {
                    name: "renderer.txt".to_string(),
                    contents: b"renderer: auto\nicd: /home/someone/.local/share/vulkan".to_vec(),
                },
                DiagnosticAttachment {
                    name: "ui.log".to_string(),
                    contents: b"INFO opened /home/someone/game.exe".to_vec(),
                },
            ],
        })
        .await
        .unwrap();

    let entries = archive_entries(&result.archive_path);
    let content = |prefix: &str| {
        entries
            .iter()
            .find(|(name, _)| name.starts_with(prefix))
            .map(|(_, contents)| String::from_utf8(contents.clone()).unwrap())
            .unwrap_or_else(|| panic!("missing {prefix}"))
    };
    assert_eq!(content("app/crash-"), "panicked at $HOME/src/main.rs:1:1");
    assert_eq!(
        content("app/renderer.txt"),
        "renderer: auto\nicd: $HOME/.local/share/vulkan"
    );
    assert_eq!(content("app/ui.log"), "INFO opened $HOME/game.exe");
}

#[tokio::test]
async fn export_without_crashes_has_no_crash_section() {
    let temp = tempdir().unwrap();
    let result = service(temp.path())
        .export(DiagnosticsRequest {
            output_file: None,
            redact_paths: true,
            output_dir: Some(temp.path().join("out")),
            attachments: Vec::new(),
        })
        .await
        .unwrap();
    let entries = archive_entries(&result.archive_path);
    assert!(entries.iter().all(|(name, _)| !name.starts_with("app/")));
}

/// A save-dialog export request for `path` with the native sections.
fn file_request(path: &Path, replace: bool) -> DiagnosticsRequest {
    DiagnosticsRequest {
        redact_paths: true,
        output_dir: None,
        attachments: vec![
            DiagnosticAttachment {
                name: "renderer.txt".to_string(),
                contents: b"renderer: vulkan\nadapter: \"GPU\"\nicd: /home/someone/.icd".to_vec(),
            },
            DiagnosticAttachment {
                name: "ui.log".to_string(),
                contents: b"INFO opened /home/someone/game.exe".to_vec(),
            },
        ],
        output_file: Some(ExportFile {
            path: path.to_path_buf(),
            replace,
        }),
    }
}

#[tokio::test]
async fn export_to_a_chosen_file_holds_native_sections_without_the_key_or_home() {
    let temp = tempdir().unwrap();
    let settings_dir = temp.path().join("settings");
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("settings.toml"),
        "steamgriddb_api_key = \"sgdb-secret-key-1234\"\n",
    )
    .unwrap();
    let out = temp.path().join("exports");
    std::fs::create_dir_all(&out).unwrap();
    let target = out.join("bundle.tar.gz");

    let result = service(temp.path())
        .with_display_home(temp.path().to_path_buf())
        .export(file_request(&target, false))
        .await
        .unwrap();

    assert_eq!(result.archive_path, std::fs::canonicalize(&target).unwrap());
    assert_eq!(result.display_path, "$HOME/exports/bundle.tar.gz");
    let entries = archive_entries(&target);
    let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
    assert!(names.contains(&"app/renderer.txt"), "{names:?}");
    assert!(names.contains(&"app/ui.log"), "{names:?}");
    for (name, contents) in &entries {
        let text = String::from_utf8_lossy(contents);
        assert!(
            !text.contains("sgdb-secret-key-1234"),
            "key leaked in {name}"
        );
        assert!(!text.contains("/home/someone"), "home leaked in {name}");
    }
    // Only the archive was written: no temporary file is left behind.
    let left: Vec<_> = std::fs::read_dir(&out).unwrap().collect();
    assert_eq!(left.len(), 1);
}

#[tokio::test]
async fn export_to_a_chosen_file_needs_replace_permission_for_an_existing_file() {
    let temp = tempdir().unwrap();
    let target = temp.path().join("bundle.tar.gz");
    std::fs::write(&target, b"old").unwrap();

    let error = service(temp.path())
        .export(file_request(&target, false))
        .await
        .unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::Conflict);
    assert_eq!(std::fs::read(&target).unwrap(), b"old");

    service(temp.path())
        .export(file_request(&target, true))
        .await
        .unwrap();
    assert!(!archive_entries(&target).is_empty());
}

#[tokio::test]
async fn export_to_a_chosen_file_refuses_store_folders_symlinks_and_wrong_names() {
    let temp = tempdir().unwrap();
    let profiles = temp.path().join("profiles");
    std::fs::create_dir_all(&profiles).unwrap();
    let elsewhere = temp.path().join("elsewhere.tar.gz");
    std::fs::write(&elsewhere, b"keep").unwrap();
    let link = temp.path().join("link.tar.gz");
    std::os::unix::fs::symlink(&elsewhere, &link).unwrap();

    for (path, replace) in [
        (profiles.join("bundle.tar.gz"), false),
        (link.clone(), true),
        (temp.path().join("bundle.zip"), false),
        (Path::new("relative.tar.gz").to_path_buf(), false),
    ] {
        let error = service(temp.path())
            .export(file_request(&path, replace))
            .await
            .unwrap_err();
        assert!(
            matches!(error.kind(), AppErrorKind::Validation { .. }),
            "{path:?}: {error:?}"
        );
    }
    assert_eq!(std::fs::read(&elsewhere).unwrap(), b"keep");
    assert!(!profiles.join("bundle.tar.gz").exists());
}
