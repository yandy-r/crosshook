use std::fs;

use super::*;

const RUNNING: &str = r#"
"Registry"
{
	"HKCU"
	{
		"Software"
		{
			"Valve"
			{
				"Steam"
				{
					"RunningAppID"		"1245620"
					"Apps"
					{
						"1245620"
						{
							"installed"		"1"
							"Running"		"1"
						}
						"570"
						{
							"installed"		"1"
							"Running"		"0"
						}
						"730"
						{
							"running"		"1"
						}
					}
				}
			}
		}
	}
}
"#;

fn ids(values: &[&str]) -> BTreeSet<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

#[test]
fn parses_running_apps_case_insensitively() {
    assert_eq!(
        parse_running_app_ids(RUNNING).unwrap(),
        ids(&["1245620", "730"])
    );
}

#[test]
fn nothing_running_yields_empty_set() {
    let idle = RUNNING
        .replace(
            "\"RunningAppID\"\t\t\"1245620\"",
            "\"RunningAppID\"\t\t\"0\"",
        )
        .replace("\"Running\"\t\t\"1\"", "\"Running\"\t\t\"0\"")
        .replace("\"running\"\t\t\"1\"", "\"running\"\t\t\"0\"");
    assert!(parse_running_app_ids(&idle).unwrap().is_empty());
}

#[test]
fn running_app_id_alone_counts() {
    let content =
        r#""Registry" { "HKCU" { "Software" { "Valve" { "Steam" { "RunningAppID" "440" } } } } }"#;
    assert_eq!(parse_running_app_ids(content).unwrap(), ids(&["440"]));
}

#[test]
fn skips_invalid_app_ids() {
    let content = r#""Registry" { "HKCU" { "Software" { "Valve" { "Steam" {
        "RunningAppID" "../x"
        "apps" { "abc" { "Running" "1" } "0000" { "Running" "1" } "1234567890123" { "Running" "1" } "42" { "Running" "1" } }
    } } } } }"#;
    assert_eq!(parse_running_app_ids(content).unwrap(), ids(&["42"]));
}

#[test]
fn missing_steam_key_or_empty_file_is_malformed() {
    for content in [r#""Registry" { }"#, "", "   "] {
        assert!(matches!(
            parse_running_app_ids(content),
            Err(RunningAppsError::Malformed)
        ));
    }
}

#[test]
fn malformed_content_is_an_error() {
    assert!(matches!(
        parse_running_app_ids(r#""Registry" {"#),
        Err(RunningAppsError::Malformed)
    ));
}

#[test]
fn reads_beneath_pinned_dir() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(STEAM_REGISTRY_FILE_NAME), RUNNING).unwrap();
    let root = PinnedRoot::open(dir.path()).unwrap();
    assert_eq!(
        read_running_app_ids(&root).unwrap(),
        ids(&["1245620", "730"])
    );
}

#[test]
fn missing_file_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let root = PinnedRoot::open(dir.path()).unwrap();
    assert!(matches!(
        read_running_app_ids(&root),
        Err(RunningAppsError::Missing)
    ));
}

#[test]
fn symlinked_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("elsewhere.vdf");
    fs::write(&target, RUNNING).unwrap();
    std::os::unix::fs::symlink(&target, dir.path().join(STEAM_REGISTRY_FILE_NAME)).unwrap();
    let root = PinnedRoot::open(dir.path()).unwrap();
    assert!(matches!(
        read_running_app_ids(&root),
        Err(RunningAppsError::Refused)
    ));
}

#[test]
fn directory_entry_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join(STEAM_REGISTRY_FILE_NAME)).unwrap();
    let root = PinnedRoot::open(dir.path()).unwrap();
    assert!(matches!(
        read_running_app_ids(&root),
        Err(RunningAppsError::Refused)
    ));
}

#[test]
fn oversized_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let file = fs::File::create(dir.path().join(STEAM_REGISTRY_FILE_NAME)).unwrap();
    file.set_len(MAX_REGISTRY_BYTES + 1).unwrap();
    let root = PinnedRoot::open(dir.path()).unwrap();
    assert!(matches!(
        read_running_app_ids(&root),
        Err(RunningAppsError::Refused)
    ));
}

#[test]
fn errors_are_path_free() {
    for error in [
        RunningAppsError::Missing,
        RunningAppsError::Refused,
        RunningAppsError::Malformed,
        RunningAppsError::Io(std::io::Error::other("/home/user/.steam")),
    ] {
        assert!(!error.to_string().contains('/'));
    }
}

#[test]
fn registry_dirs_cover_native_and_flatpak_steam() {
    let dirs = steam_registry_dirs(Path::new("/home/u"));
    assert_eq!(dirs[0], Path::new("/home/u/.steam"));
    assert_eq!(
        dirs[1],
        Path::new("/home/u/.var/app/com.valvesoftware.Steam/.steam")
    );
}
