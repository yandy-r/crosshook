//! The legacy review rows and the "Open folder" portal seam, without I/O.

// The fake portal runs on tokio from a test thread, never a UI thread.
#![allow(clippy::disallowed_methods)]

use super::*;

#[test]
fn review_rows_name_what_the_import_creates_in_classic_labels() {
    let mut profile = GameProfile::default();
    profile.game.executable_path = "/games/er/eldenring.exe".into();
    profile.trainer.path = "/trainers/er.exe".into();
    profile.launch.method = "proton_run".into();
    profile.steam.app_id = "1245620".into();
    assert_eq!(
        review_rows("elden-ring", &profile),
        [
            ("Profile name", "elden-ring"),
            ("Executable", "/games/er/eldenring.exe"),
            ("Trainer", "/trainers/er.exe"),
            ("Runner", "proton_run"),
            ("Steam app", "1245620"),
        ]
        .map(|(l, v)| (l.to_owned(), v.to_owned()))
    );
}

/// An `OpenDirectory` portal that answers with a fixed result and records
/// the file and parent window of each request.
#[derive(Default)]
struct FakeFolders {
    requests: std::sync::Mutex<Vec<(PathBuf, Option<String>)>>,
    answer: Option<PortalError>,
}

impl FolderOpener for FakeFolders {
    fn open_folder<'a>(
        &'a self,
        file: &'a Path,
        parent: Option<&'a ParentWindow>,
    ) -> super::super::portals::SendFuture<'a, Result<(), PortalError>> {
        self.requests.lock().unwrap().push((
            file.to_owned(),
            parent.map(|parent| parent.as_str().to_owned()),
        ));
        let answer = self.answer;
        Box::pin(async move { answer.map_or(Ok(()), Err) })
    }
}

fn block_on<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}

#[test]
fn the_parent_window_reaches_open_directory() {
    let folders = FakeFolders::default();
    let file = Path::new("/home/deck/exports/elden-ring.toml");
    block_on(open_folder_with(
        &folders,
        file,
        ParentWindow::parse("wayland:a1b2"),
    ))
    .unwrap();
    // With no focused window the folder still opens, without a parent.
    block_on(open_folder_with(&folders, file, None)).unwrap();
    assert_eq!(
        *folders.requests.lock().unwrap(),
        [
            (file.to_owned(), Some("wayland:a1b2".to_owned())),
            (file.to_owned(), None),
        ]
    );
}

#[test]
fn open_directory_failures_map_to_link_errors() {
    let file = Path::new("/home/deck/exports/elden-ring.toml");
    for (answer, expected) in [
        (PortalError::Missing, LinkOpenError::PortalUnavailable),
        (PortalError::Failed, LinkOpenError::Failed),
    ] {
        let folders = FakeFolders {
            answer: Some(answer),
            ..FakeFolders::default()
        };
        assert_eq!(
            block_on(open_folder_with(
                &folders,
                file,
                ParentWindow::parse("x11:1a2b")
            )),
            Err(expected)
        );
    }
}
