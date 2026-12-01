use super::*;

fn exe_request() -> FileDialogRequest {
    FileDialogRequest::open_file("Game").filter(FileFilter::new("Executables", &["exe", "bat"]))
}

#[test]
fn filters_normalize_extensions_and_match_case_insensitively() {
    let filter = FileFilter::new("Executables", &[".EXE", "bat", ""]);
    assert_eq!(filter.extensions, ["exe", "bat"]);
    assert!(filter.mime_types.is_empty());
    assert!(filter.matches(Path::new("/g/Game.Exe")));
    assert!(filter.matches(Path::new("/g/run.BAT")));
    assert!(!filter.matches(Path::new("/g/game.exe.txt")));
    assert!(!filter.matches(Path::new("/g/exe")));
    assert_eq!(filter.globs(), ["*.[eE][xX][eE]", "*.[bB][aA][tT]"]);
    assert_eq!(
        FileFilter::new("DLL", &["d3d9.dll"]).globs(),
        ["*.[dD]3[dD]9.[dD][lL][lL]"]
    );
}

#[test]
fn with_mime_types_sets_trimmed_mime_types_without_changing_matching() {
    let filter =
        FileFilter::new("Images", &["png"]).with_mime_types(&[" image/png ", "image/jpeg", ""]);
    assert_eq!(filter.mime_types, ["image/png", "image/jpeg"]);
    assert_eq!(filter.globs(), ["*.[pP][nN][gG]"]);
    assert!(filter.matches(Path::new("/g/cover.PNG")));
    assert!(!filter.matches(Path::new("/g/cover.jpg")));
    // A second call replaces, it does not append.
    assert_eq!(
        filter.with_mime_types(&["image/webp"]).mime_types,
        ["image/webp"]
    );
}

#[test]
fn image_filters_cover_the_art_kinds_and_keep_typed_paths_extension_checked() {
    let filter = FileFilter::images("Images");
    assert_eq!(filter.label, "Images");
    assert_eq!(filter.extensions, ["png", "jpg", "jpeg", "webp"]);
    assert_eq!(filter.mime_types, ["image/png", "image/jpeg", "image/webp"]);

    let request = FileDialogRequest::open_file("Cover art").filter(filter);
    for accepted in [
        "/home/deck/Pictures/cover.png",
        "/home/deck/Pictures/Cover.JPG",
        "/home/deck/Pictures/cover.jpeg",
        "/home/deck/Pictures/cover.WebP",
    ] {
        assert_eq!(check_typed_path(&request, accepted), Ok(accepted));
    }
    for (rejected, error) in [
        ("/home/deck/Pictures/cover.svg", TypedPathError::WrongType),
        ("/home/deck/Pictures/cover.gif", TypedPathError::WrongType),
        (
            "/home/deck/Pictures/cover.png.txt",
            TypedPathError::WrongType,
        ),
        ("/home/deck/Pictures/cover", TypedPathError::WrongType),
        ("cover.png", TypedPathError::NotAbsolute),
    ] {
        assert_eq!(
            check_typed_path(&request, rejected),
            Err(error),
            "{rejected}"
        );
    }
}

#[test]
fn a_typed_path_is_trimmed_and_must_be_absolute() {
    assert_eq!(
        check_typed_path(&exe_request(), "  /g/game.exe \n"),
        Ok("/g/game.exe")
    );
    for (input, error) in [
        ("", TypedPathError::Empty),
        ("   \t", TypedPathError::Empty),
        ("game.exe", TypedPathError::NotAbsolute),
        ("~/game.exe", TypedPathError::NotAbsolute),
        ("C:\\Games\\game.exe", TypedPathError::NotAbsolute),
        ("/g/ga\0me.exe", TypedPathError::UnexpectedCharacters),
        ("/g/ga\nme.exe", TypedPathError::UnexpectedCharacters),
        (
            "/g/\u{1b}[31mgame.exe",
            TypedPathError::UnexpectedCharacters,
        ),
        ("/g/game.txt", TypedPathError::WrongType),
        (
            "/home/../run/flatpak/doc/ab/x.exe",
            TypedPathError::NotCanonical,
        ),
        ("//run/user/1000/doc/ab/x.exe", TypedPathError::NotCanonical),
        (
            "/run/./user/1000/doc/ab/x.exe",
            TypedPathError::NotCanonical,
        ),
        (
            "/run/host//run/user/1000/doc/ab/x.exe",
            TypedPathError::NotCanonical,
        ),
        ("/home/u/../u/game.exe", TypedPathError::NotCanonical),
        ("/g/sub/", TypedPathError::NotCanonical),
        ("/g/game", TypedPathError::WrongType),
    ] {
        assert_eq!(
            check_typed_path(&exe_request(), input),
            Err(error),
            "input: {input:?}"
        );
    }
    let long = format!("/{}.exe", "a".repeat(MAX_TYPED_PATH_LEN));
    assert_eq!(
        check_typed_path(&exe_request(), &long),
        Err(TypedPathError::TooLong)
    );
}

#[test]
fn directories_and_unfiltered_requests_skip_the_type_check() {
    let dir = FileDialogRequest::open_directory("Prefix")
        .filter(FileFilter::new("Executables", &["exe"]));
    assert_eq!(check_typed_path(&dir, "/srv/prefix"), Ok("/srv/prefix"));
    let any = FileDialogRequest::save_file("Export", None);
    assert_eq!(check_typed_path(&any, "/tmp/out"), Ok("/tmp/out"));
}

#[test]
fn error_messages_never_echo_the_path() {
    for error in [
        TypedPathError::Empty,
        TypedPathError::TooLong,
        TypedPathError::UnexpectedCharacters,
        TypedPathError::NotAbsolute,
        TypedPathError::NotCanonical,
        TypedPathError::WrongType,
        TypedPathError::NotFound,
        TypedPathError::FolderNotFound,
        TypedPathError::Unresolved,
    ] {
        assert!(!error.message().contains("/g/"));
        assert!(error.message().ends_with('.'));
    }
}

#[test]
fn builders_set_kind_filters_folder_and_recent_list() {
    let request = FileDialogRequest::open_files("DLLs")
        .filter(FileFilter::new("DLL", &["dll"]))
        .start_in("/home/deck")
        .remember_in(RecentList::Dll);
    assert_eq!(request.kind, DialogKind::OpenFile { multiple: true });
    assert_eq!(request.start_dir.as_deref(), Some(Path::new("/home/deck")));
    assert_eq!(request.recent, Some(RecentList::Dll));
    assert_eq!(
        FileDialogRequest::save_file("Export", Some("a.toml")).kind,
        DialogKind::SaveFile {
            suggested_name: Some("a.toml".into())
        }
    );
}

#[test]
fn canonical_absolute_paths() {
    for ok in [
        "/",
        "/a",
        "/home/deck/Games/My Game/game.exe",
        "/a/.hidden",
        "/a/..b",
        "/a/b...",
    ] {
        assert!(is_canonical_absolute(ok), "{ok:?}");
    }
    for bad in [
        "", "a", "./a", "//a", "/a//b", "/a/", "/a/.", "/a/..", "/./a", "/../a", "/a/./b",
    ] {
        assert!(!is_canonical_absolute(bad), "{bad:?}");
    }
}
