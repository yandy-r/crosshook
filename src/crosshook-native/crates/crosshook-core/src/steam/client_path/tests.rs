use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::{
    is_steam_compatdata_prefix, resolve_steam_client_install_path_with,
    resolve_steam_client_install_paths_with, steam_library_root_from_compatdata,
    SteamClientPathProbe,
};

#[derive(Default)]
struct FakeFilesystem {
    dirs: HashSet<PathBuf>,
    files: HashSet<PathBuf>,
}

impl FakeFilesystem {
    fn add_root(&mut self, path: &str, marker: &str) {
        let path = Path::new(path);
        self.dirs.insert(path.join("steamapps"));
        match marker {
            "config" | "ubuntu12_32" => {
                self.dirs.insert(path.join(marker));
            }
            "steam.sh" => {
                self.files.insert(path.join(marker));
            }
            _ => panic!("unknown Steam root marker"),
        }
    }
}

impl SteamClientPathProbe for FakeFilesystem {
    fn is_dir(&self, path: &Path) -> bool {
        self.dirs.contains(path)
    }

    fn is_file(&self, path: &Path) -> bool {
        self.files.contains(path)
    }
}

#[test]
fn resolver_uses_frozen_precedence() {
    struct Case {
        name: &'static str,
        configured: &'static str,
        env: Option<&'static str>,
        compatdata: &'static str,
        home: Option<&'static str>,
        roots: &'static [(&'static str, &'static str)],
        expected: &'static str,
    }

    let cases = [
        Case {
            name: "configured default",
            configured: " /run/host/opt/configured ",
            env: Some("/opt/environment"),
            compatdata: "/opt/marker/steamapps/compatdata/42/pfx",
            home: Some("/home/test"),
            roots: &[
                ("/opt/configured", "config"),
                ("/opt/environment", "config"),
                ("/opt/marker", "config"),
                ("/home/test/.local/share/Steam", "config"),
            ],
            expected: "/opt/configured",
        },
        Case {
            name: "environment override",
            configured: "/invalid/configured",
            env: Some("/opt/environment"),
            compatdata: "/opt/marker/steamapps/compatdata/42",
            home: Some("/home/test"),
            roots: &[
                ("/opt/environment", "ubuntu12_32"),
                ("/opt/marker", "config"),
                ("/home/test/.local/share/Steam", "config"),
            ],
            expected: "/opt/environment",
        },
        Case {
            name: "compatdata marker with backslashes",
            configured: "",
            env: Some("relative/environment"),
            compatdata: r"\opt\marker\steamapps\compatdata\42\pfx",
            home: Some("/home/test"),
            roots: &[
                ("/opt/marker", "config"),
                ("/home/test/.local/share/Steam", "config"),
            ],
            expected: "/opt/marker",
        },
        Case {
            name: "nearest steam.sh ancestor",
            configured: "",
            env: None,
            compatdata: "/games/client/prefixes/game/pfx",
            home: Some("/home/test"),
            roots: &[
                ("/games/client", "steam.sh"),
                ("/home/test/.local/share/Steam", "config"),
            ],
            expected: "/games/client",
        },
        Case {
            name: "native standard root",
            configured: "",
            env: None,
            compatdata: "",
            home: Some("/home/test"),
            roots: &[
                ("/home/test/.local/share/Steam", "config"),
                ("/home/test/.steam/root", "config"),
            ],
            expected: "/home/test/.local/share/Steam",
        },
        Case {
            name: "dot steam standard root",
            configured: "",
            env: None,
            compatdata: "",
            home: Some("/home/test"),
            roots: &[("/home/test/.steam/root", "steam.sh")],
            expected: "/home/test/.steam/root",
        },
        Case {
            name: "Flatpak standard root",
            configured: "",
            env: None,
            compatdata: "",
            home: Some("/home/test"),
            roots: &[(
                "/home/test/.var/app/com.valvesoftware.Steam/data/Steam",
                "config",
            )],
            expected: "/home/test/.var/app/com.valvesoftware.Steam/data/Steam",
        },
        Case {
            name: "no valid client root",
            configured: "relative/configured",
            env: Some("../environment"),
            compatdata: "relative/compatdata",
            home: None,
            roots: &[],
            expected: "",
        },
    ];

    for case in cases {
        let mut filesystem = FakeFilesystem::default();
        for (root, marker) in case.roots {
            filesystem.add_root(root, marker);
        }
        let resolved = resolve_steam_client_install_path_with(
            case.compatdata,
            case.configured,
            case.env.map(OsStr::new),
            case.home.map(Path::new),
            &filesystem,
        );
        assert_eq!(resolved, Path::new(case.expected), "{}", case.name);
    }
}

#[test]
fn resolver_rejects_library_roots_and_parent_traversal() {
    let mut filesystem = FakeFilesystem::default();
    filesystem.dirs.insert(PathBuf::from("/library/steamapps"));
    filesystem.add_root("/safe/client", "config");

    let resolved = resolve_steam_client_install_path_with(
        "/safe/../client/steamapps/compatdata/42",
        "/library",
        None,
        None,
        &filesystem,
    );

    assert!(resolved.as_os_str().is_empty());
}

#[test]
fn recognises_compatdata_roots_and_their_pfx() {
    for path in [
        "/s/steamapps/compatdata/2322010",
        "/s/steamapps/compatdata/2322010/pfx",
    ] {
        assert!(is_steam_compatdata_prefix(Path::new(path)), "{path}");
    }
    for path in [
        "/s/steamapps/compatdata",
        "/home/u/Games/prefixes/game",
        "/home/u/Games/prefixes/game/pfx",
        "",
    ] {
        assert!(!is_steam_compatdata_prefix(Path::new(path)), "{path}");
    }
}

#[test]
fn derives_root_before_compatdata_marker() {
    assert_eq!(
        steam_library_root_from_compatdata(
            "  /home/user/.local/share/Steam/steamapps/compatdata/1245620  "
        ),
        "/home/user/.local/share/Steam"
    );
}

#[test]
fn normalizes_backslash_separators() {
    assert_eq!(
        steam_library_root_from_compatdata(r"\home\user\.steam\root\steamapps\compatdata\42"),
        "/home/user/.steam/root"
    );
}

#[test]
fn returns_empty_without_marker() {
    assert_eq!(steam_library_root_from_compatdata(""), "");
    assert_eq!(
        steam_library_root_from_compatdata("/prefixes/alpha/pfx"),
        ""
    );
}

#[test]
fn a_batch_probes_shared_client_markers_once() {
    use std::cell::Cell;

    struct CountingProbe(Cell<usize>);
    impl SteamClientPathProbe for CountingProbe {
        fn is_dir(&self, path: &Path) -> bool {
            self.0.set(self.0.get() + 1);
            matches!(path.to_str(), Some("/steam/steamapps" | "/steam/config"))
        }

        fn is_file(&self, path: &Path) -> bool {
            panic!("unexpected file probe: {}", path.display());
        }
    }

    let filesystem = CountingProbe(Cell::new(0));
    let compatdata: Vec<_> = (0..300)
        .map(|id| format!("/steam/steamapps/compatdata/{id}"))
        .collect();
    assert_eq!(
        resolve_steam_client_install_paths_with(
            compatdata.iter().map(String::as_str),
            None,
            None,
            &filesystem,
        ),
        vec![PathBuf::from("/steam"); compatdata.len()],
    );
    assert_eq!(filesystem.0.get(), 2);
}
