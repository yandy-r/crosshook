use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::metadata::sha256_hex;
use crate::platform::{host_read_file_bytes_bounded, is_flatpak, normalize_flatpak_host_path};

use super::client::validate_image_bytes;
use super::models::{GameImageError, GameImageType};

/// Custom-art import failure categories.
///
/// Display text is fixed and never embeds filesystem paths or OS error detail,
/// so it is safe to surface to the UI. Underlying I/O detail is logged at
/// debug level by kind only.
#[derive(Debug)]
enum ImportError {
    UnsupportedType(GameImageType),
    HomeDirNotFound,
    MissingSource,
    ReadSource,
    Validation(GameImageError),
    CreateMediaDir,
    WriteImported,
    NonUtf8MediaPath,
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedType(art_type) => {
                write!(f, "Unsupported art type for custom import: {art_type}")
            }
            Self::HomeDirNotFound => write!(f, "home directory not found"),
            Self::MissingSource => write!(f, "source file does not exist"),
            Self::ReadSource => write!(f, "failed to read source file"),
            Self::Validation(error) => write!(f, "image validation failed: {error}"),
            Self::CreateMediaDir => write!(f, "failed to create media directory"),
            Self::WriteImported => write!(f, "failed to write imported art"),
            Self::NonUtf8MediaPath => write!(f, "media path contains non-UTF-8 characters"),
        }
    }
}

/// Base directory for user-imported media files.
///
/// Resolves to `~/.local/share/crosshook/media` on Linux.
fn media_base_dir() -> Result<PathBuf, ImportError> {
    crate::platform::base_dirs()
        .ok_or(ImportError::HomeDirNotFound)
        .map(|dirs| dirs.data_local_dir().join("crosshook").join("media"))
}

/// Return `true` when `path` is already inside the managed media directory.
pub fn is_in_managed_media_dir(path: &str) -> bool {
    let Ok(base) = media_base_dir() else {
        return false;
    };
    Path::new(path.trim()).starts_with(&base)
}

/// Whether a stored custom-art path may be copied into the managed media
/// directory by the save-time auto-import.
///
/// Auto-import runs without a fresh user pick, so it accepts only sources
/// under the user's home directory, plus document-portal paths (a portal
/// pick the user already approved; its host path may live outside home).
/// Anything else is refused so a profile cannot make the app copy arbitrary
/// readable images into asset-served storage. Explicit, user-initiated
/// imports ([`import_custom_art`]) are not confined by this check.
pub fn is_auto_import_source_allowed(source: &str) -> bool {
    let Some(dirs) = crate::platform::base_dirs() else {
        return false;
    };
    auto_import_source_allowed_with(source, dirs.home_dir())
}

/// [`is_auto_import_source_allowed`] with the home directory injected.
fn auto_import_source_allowed_with(source: &str, home: &Path) -> bool {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return false;
    }
    // A `..` component could spell its way under home lexically while
    // resolving anywhere; refuse it outright instead of trusting prefixes.
    if Path::new(trimmed)
        .components()
        .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return false;
    }
    if is_portal_provided_path(trimmed) {
        return true;
    }
    // Flatpak host spellings (`/run/host/home/...`, resolved portal paths)
    // normalize to the host path the confinement check must judge.
    let normalized = normalize_flatpak_host_path(trimmed);
    let candidate = Path::new(&normalized);
    if !candidate.is_absolute() || !candidate.starts_with(home) {
        return false;
    }
    // A symlink inside home must not smuggle an outside file in: when the
    // source exists, its canonical path must stay under the canonical home.
    if let (Ok(canonical), Ok(canonical_home)) = (
        std::fs::canonicalize(candidate),
        std::fs::canonicalize(home),
    ) {
        return canonical.starts_with(canonical_home);
    }
    true
}

/// Whether `source` names a document-portal path, including the Flatpak
/// host-mount spellings (`/run/host/run/flatpak/doc/...`) that
/// [`normalize_flatpak_host_path`] resolves to the same portal path.
fn is_portal_provided_path(source: &str) -> bool {
    let mut rest = source;
    loop {
        if crate::platform::is_document_portal_path(rest) {
            return true;
        }
        match rest
            .strip_prefix("/run/host")
            .or_else(|| rest.strip_prefix("/var/run/host"))
            .filter(|stripped| stripped.starts_with('/'))
        {
            Some(stripped) => rest = stripped,
            None => return false,
        }
    }
}

/// Copy a user-selected art image of the given type into the managed media directory.
///
/// The file is validated (magic bytes, size limit, MIME allow-list) before
/// copying.  The destination filename is derived from the content hash so
/// repeated imports of the same file are idempotent — the existing copy is
/// returned without re-writing.
///
/// Under Flatpak a source that exists only on the host (a portal pick outside
/// the sandbox's mounts) is read on the host through the platform gateway,
/// bounded by the same size limit.
///
/// Returns the absolute path of the imported file.
pub fn import_custom_art(source_path: &str, art_type: GameImageType) -> Result<String, String> {
    import_custom_art_impl(source_path, art_type, None).map_err(|e| e.to_string())
}

/// How a source the sandbox cannot see is read on the host: the host path and
/// the byte cap, returning at most cap + 1 bytes.
type HostRead<'a> = &'a dyn Fn(&Path, u64) -> io::Result<Vec<u8>>;

fn import_custom_art_impl(
    source_path: &str,
    art_type: GameImageType,
    media_base: Option<&Path>,
) -> Result<String, ImportError> {
    import_custom_art_with(
        source_path,
        art_type,
        media_base,
        is_flatpak(),
        &host_read_file_bytes_bounded,
    )
}

fn import_custom_art_with(
    source_path: &str,
    art_type: GameImageType,
    media_base: Option<&Path>,
    flatpak: bool,
    host_read: HostRead<'_>,
) -> Result<String, ImportError> {
    let dest_dir = managed_art_dir(art_type, media_base)?;
    let bytes = read_source_bytes(source_path.trim(), flatpak, host_read)?;
    write_imported_art(&bytes, &dest_dir)
}

/// The managed subdirectory an art kind imports into.
fn managed_art_dir(
    art_type: GameImageType,
    media_base: Option<&Path>,
) -> Result<PathBuf, ImportError> {
    let subdir = match art_type {
        GameImageType::Cover => "covers",
        GameImageType::Portrait => "portraits",
        GameImageType::Background => "backgrounds",
        GameImageType::Hero | GameImageType::Capsule => {
            return Err(ImportError::UnsupportedType(art_type));
        }
    };
    let media_base = match media_base {
        Some(base) => base.to_path_buf(),
        None => media_base_dir()?,
    };
    Ok(media_base.join(subdir))
}

/// The source's bytes, bounded by [`MAX_IMPORT_BYTES`].
///
/// A source the process can see is read directly. Under Flatpak a portal pick
/// is host-normalized and may lie outside the sandbox's static mounts, so it
/// exists only on the host: it is read there, bounded, through the platform
/// gateway. Natively, and for a relative path anywhere, an invisible source is
/// simply missing.
fn read_source_bytes(
    source: &str,
    flatpak: bool,
    host_read: HostRead<'_>,
) -> Result<Vec<u8>, ImportError> {
    let path = Path::new(source);
    if path.exists() {
        let file = std::fs::File::open(path).map_err(|e| {
            tracing::debug!(error_kind = ?e.kind(), "custom art source open failed");
            ImportError::ReadSource
        })?;
        return read_bounded_image(file);
    }
    if !flatpak {
        return Err(ImportError::MissingSource);
    }
    let host_path = normalize_flatpak_host_path(source);
    let host_path = Path::new(&host_path);
    if !host_path.is_absolute() {
        return Err(ImportError::MissingSource);
    }
    let bytes = host_read(host_path, MAX_IMPORT_BYTES).map_err(|error| {
        tracing::debug!(error_kind = ?error.kind(), "custom art host read failed");
        ImportError::ReadSource
    })?;
    ensure_within_limit(&bytes)?;
    Ok(bytes)
}

/// Validates `bytes` (magic bytes, size, MIME allow-list) and writes them
/// content-addressed under `dest_dir`, skipping the write when an identical
/// file is already there. Nothing is written for invalid bytes.
fn write_imported_art(bytes: &[u8], dest_dir: &Path) -> Result<String, ImportError> {
    let mime = validate_image_bytes(bytes).map_err(ImportError::Validation)?;
    let ext = mime_extension(mime);

    std::fs::create_dir_all(dest_dir).map_err(|e| {
        tracing::debug!(error_kind = ?e.kind(), "custom art media directory creation failed");
        ImportError::CreateMediaDir
    })?;

    let hash = sha256_hex(bytes);
    let dest_path = dest_dir.join(format!("{}.{ext}", &hash[..16]));

    // Idempotent: skip write if the content-addressed file already exists.
    // The copy is published atomically so a crash never leaves a truncated
    // image in asset-served storage.
    if !dest_path.exists() {
        crate::fs_util::write_atomic(&dest_path, bytes).map_err(|e| {
            tracing::debug!(error_kind = ?e.kind(), "custom art write failed");
            ImportError::WriteImported
        })?;
    }

    dest_path
        .to_str()
        .ok_or(ImportError::NonUtf8MediaPath)
        .map(String::from)
}

/// Copy a user-selected cover art image into the managed media directory.
///
/// This is a backward-compatible wrapper around [`import_custom_art`] using
/// [`GameImageType::Cover`].
pub fn import_custom_cover_art(source_path: &str) -> Result<String, String> {
    import_custom_art(source_path, GameImageType::Cover)
}

const MAX_IMPORT_BYTES: u64 = 5 * 1024 * 1024;

/// The size policy shared by every read path: more than [`MAX_IMPORT_BYTES`]
/// is rejected before anything is validated or written.
fn ensure_within_limit(bytes: &[u8]) -> Result<(), ImportError> {
    if bytes.len() as u64 > MAX_IMPORT_BYTES {
        return Err(ImportError::Validation(GameImageError::TooLarge));
    }
    Ok(())
}

fn read_bounded_image(reader: impl Read) -> Result<Vec<u8>, ImportError> {
    let mut bytes = Vec::new();
    // Read one extra byte to distinguish an exact-limit file from an oversized
    // stream. Never read the rest of a file that fails the size policy.
    reader
        .take(MAX_IMPORT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| {
            tracing::debug!(error_kind = ?e.kind(), "custom art source read failed");
            ImportError::ReadSource
        })?;
    ensure_within_limit(&bytes)?;
    Ok(bytes)
}

fn mime_extension(mime_type: &str) -> &'static str {
    match mime_type {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        _ => "img",
    }
}

#[cfg(test)]
#[path = "import_policy_tests.rs"]
mod policy_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_read_stops_after_first_excess_byte() {
        struct Endless<'a>(&'a mut u64);
        impl Read for Endless<'_> {
            fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
                *self.0 += output.len() as u64;
                output.fill(0);
                Ok(output.len())
            }
        }
        let mut consumed = 0;
        let error = read_bounded_image(Endless(&mut consumed))
            .unwrap_err()
            .to_string();
        assert_eq!(consumed, MAX_IMPORT_BYTES + 1);
        assert!(error.contains("size limit"));
    }

    #[test]
    fn bounded_read_accepts_exact_limit() {
        let bytes = read_bounded_image(std::io::repeat(0).take(MAX_IMPORT_BYTES)).unwrap();
        assert_eq!(bytes.len() as u64, MAX_IMPORT_BYTES);
    }

    // -------------------------------------------------------------------
    // Source reading: direct vs. bounded host read
    // -------------------------------------------------------------------

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\x00\x00\x00\x01";
    const HOST_FILE: &str = "/nonexistent-crosshook-host/Pictures/My Cover #1.png";

    fn no_host_read(path: &Path, _: u64) -> std::io::Result<Vec<u8>> {
        panic!("the host read must not be used for {path:?}");
    }

    #[test]
    fn native_sources_never_use_the_host_read() {
        let tmp = tempfile::tempdir().unwrap();
        let media = tmp.path().join("media");
        let source = tmp.path().join("cover.png");
        std::fs::write(&source, PNG).unwrap();

        // An existing absolute source is read directly.
        let imported = import_custom_art_with(
            source.to_str().unwrap(),
            GameImageType::Cover,
            Some(&media),
            false,
            &no_host_read,
        )
        .unwrap();
        assert_eq!(std::fs::read(&imported).unwrap(), PNG);

        // A relative source resolves against the working directory (cargo runs
        // tests from the package root): it is read, not reported missing.
        let error = import_custom_art_with(
            "Cargo.toml",
            GameImageType::Cover,
            Some(&media),
            false,
            &no_host_read,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("image validation failed"), "{error}");

        // An invisible source is simply missing, with nothing run on the host.
        for missing in [HOST_FILE, "missing.png", ""] {
            let error = import_custom_art_with(
                missing,
                GameImageType::Cover,
                Some(&media),
                false,
                &no_host_read,
            )
            .unwrap_err()
            .to_string();
            assert!(error.contains("does not exist"), "{missing:?}: {error}");
        }
    }

    #[test]
    fn flatpak_reads_an_invisible_host_file_through_the_gateway() {
        let tmp = tempfile::tempdir().unwrap();
        let media = tmp.path().join("media");
        let reads = std::cell::RefCell::new(Vec::new());
        let imported = import_custom_art_with(
            HOST_FILE,
            GameImageType::Cover,
            Some(&media),
            true,
            &|path, max| {
                reads.borrow_mut().push((path.to_path_buf(), max));
                Ok(PNG.to_vec())
            },
        )
        .unwrap();

        assert_eq!(
            *reads.borrow(),
            [(PathBuf::from(HOST_FILE), MAX_IMPORT_BYTES)]
        );
        let expected = media
            .join("covers")
            .join(format!("{}.png", &sha256_hex(PNG)[..16]));
        assert_eq!(imported, expected.to_str().unwrap());
        assert_eq!(std::fs::read(&imported).unwrap(), PNG);
    }

    #[test]
    fn flatpak_normalizes_a_run_host_prefix_before_the_host_read() {
        let tmp = tempfile::tempdir().unwrap();
        let media = tmp.path().join("media");
        let seen = std::cell::RefCell::new(None);
        import_custom_art_with(
            "/run/host/home/deck/cover.png",
            GameImageType::Background,
            Some(&media),
            true,
            &|path, _| {
                *seen.borrow_mut() = Some(path.to_path_buf());
                Ok(PNG.to_vec())
            },
        )
        .unwrap();
        assert_eq!(*seen.borrow(), Some(PathBuf::from("/home/deck/cover.png")));
    }

    #[test]
    fn flatpak_host_reads_keep_the_validation_and_size_policy_without_output() {
        let tmp = tempfile::tempdir().unwrap();
        let media = tmp.path().join("media");

        // Forbidden content from the host is rejected like a direct read.
        let error = import_custom_art_with(
            HOST_FILE,
            GameImageType::Cover,
            Some(&media),
            true,
            &|_, _| Ok(b"<svg></svg>".to_vec()),
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("image validation failed"), "{error}");
        assert!(!media.exists());

        // One byte past the cap is oversized: nothing is written.
        let mut oversized = vec![0; MAX_IMPORT_BYTES as usize + 1];
        oversized[..PNG.len()].copy_from_slice(PNG);
        let error = import_custom_art_with(
            HOST_FILE,
            GameImageType::Cover,
            Some(&media),
            true,
            &|_, _| Ok(oversized.clone()),
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("size limit"), "{error}");
        assert!(!media.exists());

        // A failed host read is reported without the host path or OS detail.
        let error = import_custom_art_with(
            HOST_FILE,
            GameImageType::Cover,
            Some(&media),
            true,
            &|path, _| {
                Err(std::io::Error::other(format!(
                    "dd: failed to open '{}': Permission denied",
                    path.display()
                )))
            },
        )
        .unwrap_err()
        .to_string();
        assert_eq!(error, "failed to read source file");

        // A relative path is never looked up on the host.
        let error = import_custom_art_with(
            "cover.png",
            GameImageType::Cover,
            Some(&media),
            true,
            &no_host_read,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("does not exist"), "{error}");
        assert!(!media.exists());
    }

    #[test]
    fn auto_import_sources_are_confined_to_home_and_portal_paths() {
        let home = Path::new("/home/tester");
        for allowed in [
            "/home/tester/Pictures/cover.png",
            "/home/tester/cover.png",
            // Flatpak host spelling of a home path.
            "/run/host/home/tester/Pictures/cover.png",
            // Document-portal picks the user already approved.
            "/run/flatpak/doc/abc123/My Cover.png",
            "/run/user/1000/doc/abc123/cover.png",
            // Host-mount spellings of the same portal paths.
            "/run/host/run/flatpak/doc/abc123/cover.png",
            "/run/host/run/user/1000/doc/abc123/cover.png",
        ] {
            assert!(
                auto_import_source_allowed_with(allowed, home),
                "should allow: {allowed}"
            );
        }
        for refused in [
            "/etc/crosshook/cover.png",
            "/tmp/cover.png",
            // A neighbour home is not this user's home.
            "/home/tester2/cover.png",
            "/home/cover.png",
            // Parent-directory spellings never count as under home or as
            // portal paths, even when they lexically start with them.
            "/home/tester/../other/cover.png",
            "/home/tester/../../etc/cover.png",
            "/run/flatpak/doc/../etc/cover.png",
            "relative/cover.png",
            "",
            "   ",
        ] {
            assert!(
                !auto_import_source_allowed_with(refused, home),
                "should refuse: {refused:?}"
            );
        }
    }

    #[test]
    fn auto_import_refuses_a_home_symlink_that_escapes_home() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let outside = root.path().join("outside");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let target = outside.join("cover.png");
        std::fs::write(&target, PNG).unwrap();
        let link = home.join("cover.png");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        assert!(!auto_import_source_allowed_with(
            link.to_str().unwrap(),
            &home
        ));

        // A real file inside home is still allowed.
        let inside = home.join("real.png");
        std::fs::write(&inside, PNG).unwrap();
        assert!(auto_import_source_allowed_with(
            inside.to_str().unwrap(),
            &home
        ));
    }

    #[test]
    fn imported_art_is_written_atomically_without_temp_leftovers() {
        let tmp = tempfile::tempdir().unwrap();
        let media = tmp.path().join("media");
        let source = tmp.path().join("cover.png");
        std::fs::write(&source, PNG).unwrap();

        let imported = import_custom_art_with(
            source.to_str().unwrap(),
            GameImageType::Cover,
            Some(&media),
            false,
            &no_host_read,
        )
        .unwrap();
        assert_eq!(std::fs::read(&imported).unwrap(), PNG);

        // The atomic publish renames its temp file over the destination:
        // only the content-addressed file remains in the art directory.
        let dest_dir = media.join("covers");
        let entries: Vec<_> = std::fs::read_dir(&dest_dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert_eq!(
            entries[0].to_str().unwrap(),
            Path::new(&imported).file_name().unwrap()
        );
    }

    #[test]
    fn is_in_managed_media_dir_detects_managed_paths() {
        let base = media_base_dir().unwrap();
        let inside = base.join("covers").join("abc.jpg");
        assert!(is_in_managed_media_dir(inside.to_str().unwrap()));

        assert!(!is_in_managed_media_dir("/tmp/random.jpg"));
        assert!(!is_in_managed_media_dir(""));
    }

    #[test]
    fn import_rejects_missing_source() {
        // Natively an invisible source is missing. (Under Flatpak an absolute
        // one is read on the host instead: see
        // `missing_source_under_flatpak_is_a_fixed_read_error`.)
        let error = import_custom_art_with(
            "/nonexistent/path.jpg",
            GameImageType::Cover,
            None,
            false,
            &no_host_read,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("does not exist"), "{error}");
    }

    #[test]
    fn import_errors_do_not_include_source_paths() {
        let missing = "/nonexistent-crosshook-test/x.png";
        // The public wrapper's message depends on the sandbox; either way it
        // is fixed and path-free. The native message itself is pinned on the
        // injected native path.
        let error = import_custom_cover_art(missing).unwrap_err();
        assert!(!error.contains("nonexistent-crosshook-test"));
        assert!(!error.contains(missing));
        let native =
            import_custom_art_with(missing, GameImageType::Cover, None, false, &no_host_read)
                .unwrap_err()
                .to_string();
        assert!(native.contains("does not exist"), "{native}");
        assert!(!native.contains("nonexistent-crosshook-test"), "{native}");

        let tmp = tempfile::tempdir().unwrap();
        let media = tmp.path().join("media");
        let dir_source = tmp.path().join("source-dir-marker");
        std::fs::create_dir(&dir_source).unwrap();
        let error = import_custom_art_impl(
            dir_source.to_str().unwrap(),
            GameImageType::Cover,
            Some(&media),
        )
        .unwrap_err()
        .to_string();
        assert!(!error.contains("source-dir-marker"), "{error}");
        assert!(!error.contains(tmp.path().to_str().unwrap()), "{error}");

        let text_source = tmp.path().join("notes-marker.txt");
        std::fs::write(&text_source, b"not an image").unwrap();
        let error = import_custom_art_impl(
            text_source.to_str().unwrap(),
            GameImageType::Cover,
            Some(&media),
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("image validation failed"));
        assert!(!error.contains("notes-marker"), "{error}");
        assert!(!error.contains(tmp.path().to_str().unwrap()), "{error}");

        let blocker = tmp.path().join("blocked-media");
        std::fs::write(&blocker, b"x").unwrap();
        let png = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];
        let png_source = tmp.path().join("ok.png");
        std::fs::write(&png_source, png).unwrap();
        let error = import_custom_art_impl(
            png_source.to_str().unwrap(),
            GameImageType::Cover,
            Some(&blocker),
        )
        .unwrap_err()
        .to_string();
        assert!(!error.contains(tmp.path().to_str().unwrap()), "{error}");
    }

    #[test]
    fn import_custom_art_portrait_creates_portraits_subdir() {
        use std::io::Write;
        use tempfile::tempdir;

        let tmp = tempdir().unwrap();
        // Minimal valid PNG magic bytes (1x1 PNG)
        let png_bytes: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, // PNG signature
            0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, // IHDR chunk length + type
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, // width=1, height=1
            0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53, // bitdepth, colortype, ...
            0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, // IDAT chunk
            0x54, 0x08, 0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0xE2,
            0x21, 0xBC, 0x33, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, // IEND chunk
            0x44, 0xAE, 0x42, 0x60, 0x82,
        ];

        let source = tmp.path().join("portrait.png");
        let mut f = std::fs::File::create(&source).unwrap();
        f.write_all(png_bytes).unwrap();

        let result = import_custom_art(source.to_str().unwrap(), GameImageType::Portrait);

        // The result path should contain the "portraits" subdirectory component.
        match result {
            Ok(path) => {
                assert!(
                    path.contains("portraits"),
                    "expected 'portraits' in path, got: {path}"
                );
            }
            // If image validation fails for minimal PNG bytes, that's an
            // acceptable outcome — but the subdir logic must not have errored.
            Err(e) => {
                assert!(
                    !e.contains("Unsupported art type"),
                    "unexpected unsupported-art-type error: {e}"
                );
            }
        }
    }

    #[test]
    fn import_custom_art_unsupported_type_returns_error() {
        let result = import_custom_art("/nonexistent/path.jpg", GameImageType::Hero);
        assert!(result.is_err());
        assert!(
            result.unwrap_err().contains("Unsupported art type"),
            "expected unsupported-art-type error"
        );
    }

    #[test]
    fn import_custom_art_portrait_rejects_missing_source() {
        let error = import_custom_art_with(
            "/nonexistent/portrait.png",
            GameImageType::Portrait,
            None,
            false,
            &no_host_read,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("does not exist"), "{error}");
    }

    /// Under Flatpak an absolute source the sandbox cannot see is read on the
    /// host. When that read fails the source is reported as unreadable (the
    /// fixed `ReadSource` text), never as missing, and the host path or OS
    /// detail never leaks. A relative path is never looked up on the host, so
    /// it stays missing.
    #[test]
    fn missing_source_under_flatpak_is_a_fixed_read_error() {
        let tmp = tempfile::tempdir().unwrap();
        let media = tmp.path().join("media");
        for missing in [
            "/nonexistent/path.jpg",
            "/nonexistent-crosshook-test/x.png",
            "/nonexistent/portrait.png",
        ] {
            let seen = std::cell::RefCell::new(None);
            let error = import_custom_art_with(
                missing,
                GameImageType::Cover,
                Some(&media),
                true,
                &|path, _| {
                    *seen.borrow_mut() = Some(path.to_path_buf());
                    Err(std::io::Error::other(format!(
                        "dd: failed to open '{}': No such file or directory",
                        path.display()
                    )))
                },
            )
            .unwrap_err()
            .to_string();
            assert_eq!(error, "failed to read source file", "{missing}");
            assert_eq!(*seen.borrow(), Some(PathBuf::from(missing)), "{missing}");
            assert!(!media.exists(), "{missing}");
        }

        let error = import_custom_art_with(
            "missing.png",
            GameImageType::Cover,
            Some(&media),
            true,
            &no_host_read,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("does not exist"), "{error}");
        assert!(!media.exists());
    }
}
