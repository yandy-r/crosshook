// Test fakes stat temp files and run tokio from test threads, never a UI thread.
#![allow(clippy::disallowed_methods)]

use std::sync::Mutex;

use super::*;
use crate::platform::dialogs::FileFilter;

/// A FileChooser portal that answers with a fixed result and records the
/// parent window handle of each request.
struct FakePortal(Result<PortalPick, PortalError>, Mutex<Vec<Option<String>>>);

impl FakePortal {
    fn new(answer: Result<PortalPick, PortalError>) -> Self {
        Self(answer, Mutex::default())
    }
}

impl FilePortal for FakePortal {
    fn pick<'a>(
        &'a self,
        _: &'a FileDialogRequest,
        parent: Option<&'a ParentWindow>,
    ) -> SendFuture<'a, Result<PortalPick, PortalError>> {
        self.1
            .lock()
            .unwrap()
            .push(parent.map(|parent| parent.as_str().to_owned()));
        let answer = self.0.clone();
        Box::pin(async move { answer })
    }
}

/// An OpenURI portal that records what it was asked to open, and with which
/// parent window.
#[derive(Default)]
struct FakeOpener {
    opened: Mutex<Vec<String>>,
    parents: Mutex<Vec<Option<String>>>,
    answer: Option<PortalError>,
}

impl UriOpener for FakeOpener {
    fn open_uri<'a>(
        &'a self,
        url: &'a crosshook_app::external_links::Url,
        parent: Option<&'a ParentWindow>,
    ) -> SendFuture<'a, Result<(), PortalError>> {
        self.opened.lock().unwrap().push(url.as_str().to_owned());
        self.parents
            .lock()
            .unwrap()
            .push(parent.map(|parent| parent.as_str().to_owned()));
        let answer = self.answer;
        Box::pin(async move { answer.map_or(Ok(()), Err) })
    }
}

#[derive(Default)]
struct FakeRecents(Mutex<Vec<(RecentList, PathBuf)>>);

impl RecentSink for FakeRecents {
    fn remember<'a>(&'a self, list: RecentList, path: &'a Path) -> SendFuture<'a, ()> {
        self.0.lock().unwrap().push((list, path.to_owned()));
        Box::pin(async {})
    }
}

fn block_on<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

fn game_request() -> FileDialogRequest {
    FileDialogRequest::open_file("Choose the game executable")
        .filter(FileFilter::new("Windows executables", &["exe"]))
        .remember_in(RecentList::Game)
}

#[test]
fn a_missing_portal_asks_for_the_typed_path_fallback() {
    let missing = FakePortal::new(Err(PortalError::Missing));
    assert_eq!(
        block_on(pick_with(&missing, game_request(), None)),
        PickOutcome::PortalUnavailable(PortalProblem::Missing)
    );
    let failed = FakePortal::new(Err(PortalError::Failed));
    assert_eq!(
        block_on(pick_with(&failed, game_request(), None)),
        PickOutcome::PortalUnavailable(PortalProblem::Failed)
    );
}

#[test]
fn a_pick_is_resolved_to_a_host_path() {
    let portal = FakePortal::new(Ok(PortalPick::Paths(vec![
        PathBuf::from("/run/host/home/deck/Games/game.exe"),
        PathBuf::from("/home/deck/other.exe"),
    ])));
    // Single pick: the extra path is dropped; `/run/host` is stripped.
    assert_eq!(
        block_on(pick_with(&portal, game_request(), None)),
        PickOutcome::Picked(vec![PathBuf::from("/home/deck/Games/game.exe").into()])
    );
}

#[test]
fn a_cancelled_or_empty_pick_returns_nothing() {
    let cancelled = FakePortal::new(Ok(PortalPick::Cancelled));
    assert_eq!(
        block_on(pick_with(&cancelled, game_request(), None)),
        PickOutcome::Cancelled
    );
    // Only non-local URIs were picked (dropped by the portal adapter).
    let empty = FakePortal::new(Ok(PortalPick::Paths(Vec::new())));
    assert_eq!(
        block_on(pick_with(&empty, game_request(), None)),
        PickOutcome::Unresolved
    );
}

#[test]
fn non_canonical_or_unresolvable_picks_are_refused() {
    for path in [
        "/run/user/1000/doc/abc123/../escape.exe",
        "/home/../run/flatpak/doc/ab/x.exe",
        "//run/user/1000/doc/ab/x.exe",
        "/run/./user/1000/doc/ab/x.exe",
        "/run/host//run/user/1000/doc/ab/x.exe",
        "relative/game.exe",
    ] {
        let portal = FakePortal::new(Ok(PortalPick::Paths(vec![PathBuf::from(path)])));
        assert_eq!(
            block_on(pick_with(&portal, game_request(), None)),
            PickOutcome::Unresolved,
            "path: {path:?}"
        );
    }
}

#[test]
fn accepted_paths_are_remembered_newest_first() {
    let recents = FakeRecents::default();
    let paths = [PathBuf::from("/g/a.exe"), PathBuf::from("/g/b.exe")];
    block_on(remember_with(&recents, RecentList::Dll, &paths));
    // Pushed last to first, so `a.exe` (pushed last) is newest.
    assert_eq!(
        *recents.0.lock().unwrap(),
        [
            (RecentList::Dll, PathBuf::from("/g/b.exe")),
            (RecentList::Dll, PathBuf::from("/g/a.exe")),
        ]
    );
}

#[test]
fn a_typed_path_is_checked_and_resolved() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("Game.EXE");
    std::fs::write(&game, b"MZ").unwrap();

    let typed = format!("  {}  ", game.display());
    assert_eq!(
        block_on(resolve_typed_with(game_request(), typed)),
        Ok(TypedPath::Ready(game))
    );

    let missing = dir.path().join("missing.exe").display().to_string();
    assert_eq!(
        block_on(resolve_typed_with(game_request(), missing)),
        Err(TypedPathError::NotFound)
    );
    let wrong_type = dir.path().join("notes.txt").display().to_string();
    assert_eq!(
        block_on(resolve_typed_with(game_request(), wrong_type)),
        Err(TypedPathError::WrongType)
    );
    let directory_as_file = format!("{}/sub.exe", dir.path().display());
    std::fs::create_dir(&directory_as_file).unwrap();
    assert_eq!(
        block_on(resolve_typed_with(game_request(), directory_as_file)),
        Err(TypedPathError::NotFound)
    );
}

#[test]
fn a_typed_directory_and_save_target_are_checked_on_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().display().to_string();
    assert_eq!(
        block_on(resolve_typed_with(
            FileDialogRequest::open_directory("Prefix"),
            folder.clone()
        )),
        Ok(TypedPath::Ready(dir.path().to_path_buf()))
    );
    let save = FileDialogRequest::save_file("Export", Some("profile.toml"))
        .filter(FileFilter::new("TOML", &["toml"]));
    let target = format!("{folder}/profile.toml");
    assert_eq!(
        block_on(resolve_typed_with(save.clone(), target.clone())),
        Ok(TypedPath::Ready(PathBuf::from(&target)))
    );
    std::fs::write(&target, b"original").unwrap();
    assert_eq!(
        block_on(resolve_typed_with(save.clone(), target.clone())),
        Ok(TypedPath::ExistingFile(PathBuf::from(&target)))
    );
    let link = format!("{folder}/link.toml");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert_eq!(
        block_on(resolve_typed_with(save.clone(), link)),
        Err(TypedPathError::InvalidSaveTarget)
    );
    assert_eq!(
        block_on(resolve_typed_with(
            save,
            format!("{folder}/missing/profile.toml")
        )),
        Err(TypedPathError::FolderNotFound)
    );
}

#[test]
fn typed_document_portal_tricks_are_refused_before_resolution() {
    for (input, error) in [
        (
            "/run/flatpak/doc/abc/../x.exe",
            TypedPathError::NotCanonical,
        ),
        (
            "/home/../run/flatpak/doc/ab/x.exe",
            TypedPathError::NotCanonical,
        ),
        ("//run/user/1000/doc/ab/x.exe", TypedPathError::NotCanonical),
        ("/run/user/1000/doc/", TypedPathError::NotCanonical),
        ("/run/user/1000/doc/ab", TypedPathError::Unresolved),
    ] {
        assert_eq!(
            block_on(resolve_typed_with(
                FileDialogRequest::open_directory("Folder"),
                input.into()
            )),
            Err(error),
            "input: {input:?}"
        );
    }
}

#[test]
fn allowed_links_reach_the_portal_normalized() {
    let opener = FakeOpener::default();
    block_on(open_link_with(
        &opener,
        "https://WWW.ProtonDB.com:443/app/1245620",
        None,
    ))
    .unwrap();
    block_on(open_link_with(
        &opener,
        "https://www.steamgriddb.com/game/1",
        None,
    ))
    .unwrap();
    assert_eq!(
        *opener.opened.lock().unwrap(),
        [
            "https://www.protondb.com/app/1245620",
            "https://www.steamgriddb.com/game/1"
        ]
    );
}

#[test]
fn refused_links_never_reach_the_portal() {
    let opener = FakeOpener::default();
    for input in [
        "",
        "http://www.protondb.com/",
        "https://protondb.com.evil.tld/",
        "https://www.protondb.com@evil.tld/",
        "https://pr\u{043e}tondb.com/",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "https://www.protondb.com/\n",
    ] {
        assert_eq!(
            block_on(open_link_with(&opener, input, None)),
            Err(LinkOpenError::NotAllowed),
            "input: {input:?}"
        );
    }
    assert!(opener.opened.lock().unwrap().is_empty());
}

#[test]
fn portal_failures_are_reported_for_allowed_links() {
    let missing = FakeOpener {
        answer: Some(PortalError::Missing),
        ..FakeOpener::default()
    };
    assert_eq!(
        block_on(open_link_with(&missing, "https://www.protondb.com/", None)),
        Err(LinkOpenError::PortalUnavailable)
    );
    let failed = FakeOpener {
        answer: Some(PortalError::Failed),
        ..FakeOpener::default()
    };
    assert_eq!(
        block_on(open_link_with(&failed, "https://www.protondb.com/", None)),
        Err(LinkOpenError::Failed)
    );
}

#[test]
fn the_parent_window_reaches_the_file_chooser() {
    let portal = FakePortal::new(Ok(PortalPick::Cancelled));
    block_on(pick_with(
        &portal,
        game_request(),
        Some(ParentWindow::parse("wayland:a1b2").unwrap()),
    ));
    block_on(pick_with(&portal, game_request(), None));
    // The first request is modal to the window; with no window the dialog
    // is still shown, without a parent.
    assert_eq!(
        *portal.1.lock().unwrap(),
        [Some("wayland:a1b2".to_owned()), None]
    );
}

#[test]
fn the_parent_window_reaches_open_uri_but_never_widens_the_allow_list() {
    let opener = FakeOpener::default();
    block_on(open_link_with(
        &opener,
        "https://www.protondb.com/",
        Some(ParentWindow::parse("x11:1a2b").unwrap()),
    ))
    .unwrap();
    assert_eq!(
        block_on(open_link_with(
            &opener,
            "https://evil.tld/",
            Some(ParentWindow::parse("x11:1a2b").unwrap()),
        )),
        Err(LinkOpenError::NotAllowed)
    );
    assert_eq!(
        *opener.opened.lock().unwrap(),
        ["https://www.protondb.com/"]
    );
    assert_eq!(
        *opener.parents.lock().unwrap(),
        [Some("x11:1a2b".to_owned())]
    );
}
