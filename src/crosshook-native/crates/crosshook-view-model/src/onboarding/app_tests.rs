use crosshook_app::services::onboarding::CachedHostReadinessSnapshot;
use crosshook_core::onboarding::{
    HostToolCheckResult, HostToolInstallCommand, ReadinessCheckResult, SteamDeckCaveats,
    UmuInstallGuidance,
};
use crosshook_core::profile::health::{HealthIssue, HealthIssueSeverity};

use super::*;

fn issue(severity: HealthIssueSeverity, remediation: &str) -> HealthIssue {
    HealthIssue {
        field: "proton_path".into(),
        path: "/opt/proton".into(),
        message: "Proton is missing".into(),
        remediation: remediation.into(),
        severity,
    }
}

fn tool(guidance: Option<HostToolInstallCommand>, docs_url: &str) -> HostToolCheckResult {
    HostToolCheckResult {
        tool_id: "gamescope".into(),
        display_name: "Gamescope".into(),
        is_available: false,
        is_required: true,
        category: "performance".into(),
        docs_url: docs_url.into(),
        tool_version: Some("3.14".into()),
        resolved_path: Some("/usr/bin/gamescope".into()),
        install_guidance: guidance,
    }
}

fn guidance() -> HostToolInstallCommand {
    HostToolInstallCommand {
        distro_family: "Arch".into(),
        command: "sudo pacman -S gamescope".into(),
        alternatives: "flatpak install gamescope".into(),
    }
}

#[test]
fn every_core_severity_maps_to_its_namesake() {
    assert_eq!(
        CheckSeverity::from(&HealthIssueSeverity::Error),
        CheckSeverity::Error
    );
    assert_eq!(
        CheckSeverity::from(&HealthIssueSeverity::Warning),
        CheckSeverity::Warning
    );
    assert_eq!(
        CheckSeverity::from(&HealthIssueSeverity::Info),
        CheckSeverity::Info
    );
}

#[test]
fn a_check_keeps_its_text_and_drops_a_blank_remediation() {
    let with = ReadinessCheck::from(&issue(HealthIssueSeverity::Warning, "Install Proton"));
    assert_eq!(with.field, "proton_path");
    assert_eq!(with.path, "/opt/proton");
    assert_eq!(with.message, "Proton is missing");
    assert_eq!(with.severity, CheckSeverity::Warning);
    assert_eq!(with.remediation.as_deref(), Some("Install Proton"));

    for blank in ["", "  "] {
        let without = ReadinessCheck::from(&issue(HealthIssueSeverity::Error, blank));
        assert_eq!(without.remediation, None);
    }
}

#[test]
fn a_tool_row_carries_its_install_guidance_and_docs() {
    let row = HostToolRow::from(&tool(Some(guidance()), "https://example.test/gamescope"));
    assert_eq!(row.tool_id, "gamescope");
    assert_eq!(row.display_name, "Gamescope");
    assert_eq!(row.category, "performance");
    assert!(!row.is_available);
    assert!(row.is_required);
    assert_eq!(row.install_distro_family.as_deref(), Some("Arch"));
    assert_eq!(
        row.install_command.as_deref(),
        Some("sudo pacman -S gamescope")
    );
    assert_eq!(
        row.alternatives.as_deref(),
        Some("flatpak install gamescope")
    );
    assert_eq!(
        row.docs_url.as_deref(),
        Some("https://example.test/gamescope")
    );
    assert!(has_install_help(&row));
}

#[test]
fn a_tool_without_guidance_or_docs_has_no_install_help() {
    let row = HostToolRow::from(&tool(None, ""));
    assert_eq!(row.install_distro_family, None);
    assert_eq!(row.install_command, None);
    assert_eq!(row.alternatives, None);
    assert_eq!(row.docs_url, None);
    assert!(!has_install_help(&row));
}

#[test]
fn a_live_result_converts_every_part() {
    let result = ReadinessCheckResult {
        checks: vec![
            issue(HealthIssueSeverity::Error, "fix it"),
            issue(HealthIssueSeverity::Info, ""),
        ],
        all_passed: false,
        critical_failures: 1,
        warnings: 2,
        umu_install_guidance: Some(UmuInstallGuidance {
            install_command: "flatpak-spawn --host pipx install umu-launcher".into(),
            docs_url: "https://example.test/umu".into(),
            description: "umu is missing".into(),
        }),
        steam_deck_caveats: Some(SteamDeckCaveats {
            description: "Deck".into(),
            items: vec!["a".into(), "b".into()],
            docs_url: "https://example.test/deck".into(),
        }),
        tool_checks: vec![tool(None, "")],
        detected_distro_family: "SteamOS".into(),
    };
    let snapshot = ReadinessSnapshot::from(&result);
    assert_eq!(snapshot.checks.len(), 2);
    assert_eq!(snapshot.checks[0].severity, CheckSeverity::Error);
    assert_eq!(snapshot.checks[1].remediation, None);
    assert_eq!(snapshot.tools.len(), 1);
    assert_eq!(snapshot.detected_distro_family, "SteamOS");
    assert!(!snapshot.all_passed);
    assert_eq!(snapshot.critical_failures, 1);
    assert_eq!(snapshot.warnings, 2);
    assert_eq!(
        snapshot.umu_guidance,
        Some(UmuGuidance {
            install_command: Some("flatpak-spawn --host pipx install umu-launcher".into()),
            docs_url: Some("https://example.test/umu".into()),
            description: "umu is missing".into(),
        })
    );
    assert_eq!(
        snapshot.deck_caveats,
        Some(DeckCaveats {
            description: "Deck".into(),
            items: vec!["a".into(), "b".into()],
            docs_url: Some("https://example.test/deck".into()),
        })
    );
    assert_eq!(snapshot.checked_at, None);
}

#[test]
fn a_passing_result_without_guidance_has_none() {
    let result = ReadinessCheckResult {
        checks: Vec::new(),
        all_passed: true,
        critical_failures: 0,
        warnings: 0,
        umu_install_guidance: None,
        steam_deck_caveats: None,
        tool_checks: Vec::new(),
        detected_distro_family: String::new(),
    };
    let snapshot = ReadinessSnapshot::from(&result);
    assert!(snapshot.all_passed);
    assert!(snapshot.umu_guidance.is_none());
    assert!(snapshot.deck_caveats.is_none());
    assert_eq!(snapshot.checked_at, None);
}

#[test]
fn a_cached_snapshot_has_tools_counts_and_its_stamp_only() {
    let cached = CachedHostReadinessSnapshot {
        checked_at: "2026-12-02T10:42:00Z".into(),
        detected_distro_family: "Arch".into(),
        tool_checks: vec![tool(Some(guidance()), "")],
        all_passed: false,
        critical_failures: 3,
        warnings: 1,
    };
    let snapshot = ReadinessSnapshot::from(&cached);
    assert!(snapshot.checks.is_empty());
    assert!(snapshot.umu_guidance.is_none());
    assert!(snapshot.deck_caveats.is_none());
    assert_eq!(snapshot.tools.len(), 1);
    assert_eq!(
        snapshot.tools[0].install_command.as_deref(),
        Some("sudo pacman -S gamescope")
    );
    assert_eq!(snapshot.detected_distro_family, "Arch");
    assert!(!snapshot.all_passed);
    assert_eq!(snapshot.critical_failures, 3);
    assert_eq!(snapshot.warnings, 1);
    assert_eq!(
        snapshot.checked_at, None,
        "the bridge formats the stored stamp into a label"
    );
}

#[test]
fn only_an_https_docs_url_is_kept() {
    for (url, kept) in [
        ("https://example.test/docs", true),
        ("HTTPS://example.test/docs", true),
        ("Https://example.test/docs", true),
        ("  https://example.test/docs ", true),
        ("http://example.test/docs", false),
        ("file:///etc/passwd", false),
        ("javascript:alert(1)", false),
        ("ftp://example.test", false),
        ("example.test/docs", false),
        ("httpsx://example.test", false),
        ("https:/example.test", false),
        ("", false),
        ("é", false),
        ("https://", false),
        ("https:///path", false),
        ("https://?q", false),
        ("https://:443/docs", false),
        ("https://example.test:8443/docs", true),
        ("https://[::1]/docs", true),
        ("https://x\n--flag", false),
        ("https://exa mple.test", false),
        ("https://example.test/a\tb", false),
        ("https://github.com@evil.example/", false),
        ("https://user:pw@example.test/", false),
        ("https://example.test\\@evil.example/", false),
        ("https://exämple.test/", false),
        ("https://example.test/\u{202E}gpj", false),
        ("https://example.test/docs?a=b@c", true),
        ("https://example.test:/docs", true),
        ("https://example.test:65535/docs", true),
        ("https://example.test:bad/docs", false),
        ("https://example.test:70000/docs", false),
        ("https://example.test:123456/docs", false),
        ("https://a:b:443/docs", false),
        ("https://[::1]:8443/docs", true),
        ("https://[::1]x/docs", false),
        ("https://[]/docs", false),
        ("https://[::1/docs", false),
        ("https://[evil.example]/docs", false),
        // Moved from the nag bridge with its link check (YAN-2814).
        ("https://github.com/a/b", true),
        ("https://example.test\\x", false),
        ("https://example.test/\u{00AD}", false),
        ("   ", false),
    ] {
        let row = HostToolRow::from(&tool(None, url));
        assert_eq!(row.docs_url.is_some(), kept, "{url:?}");
        if kept {
            assert_eq!(row.docs_url.as_deref(), Some(url.trim()));
        }
    }
}

#[test]
fn umu_and_deck_guidance_drop_a_non_https_docs_url() {
    let result = ReadinessCheckResult {
        checks: Vec::new(),
        all_passed: true,
        critical_failures: 0,
        warnings: 0,
        umu_install_guidance: Some(UmuInstallGuidance {
            install_command: "pipx install umu-launcher".into(),
            docs_url: "http://example.test/umu".into(),
            description: "umu".into(),
        }),
        steam_deck_caveats: Some(SteamDeckCaveats {
            description: "Deck".into(),
            items: vec!["a".into()],
            docs_url: "file:///home/user/deck.html".into(),
        }),
        tool_checks: Vec::new(),
        detected_distro_family: String::new(),
    };
    let snapshot = ReadinessSnapshot::from(&result);
    let umu = snapshot.umu_guidance.expect("guidance stays");
    assert_eq!(umu.docs_url, None);
    assert_eq!(
        umu.install_command.as_deref(),
        Some("pipx install umu-launcher")
    );
    let deck = snapshot.deck_caveats.expect("caveats stay");
    assert_eq!(deck.docs_url, None);
    assert_eq!(deck.items, ["a"]);
}

#[test]
fn a_command_with_an_unsafe_character_is_dropped_but_alternatives_stay() {
    for bad in [
        "sudo pacman -S x\nrm -rf ~",
        "a\rb",
        "tab\there",
        "esc\u{1b}[31m",
        "nul\0",
        "line\u{2028}sep",
        "para\u{2029}sep",
        "rlo\u{202E}x",
        "lri\u{2066}x",
        "zw\u{200B}x",
        "lrm\u{200E}x",
        "bom\u{FEFF}x",
        "alm\u{061C}x",
        "sudo pacman -S game\u{2060}scope",
        "shy\u{00AD}x",
        "vs\u{FE0F}x",
        "tag\u{E0041}x",
    ] {
        let row = HostToolRow::from(&tool(
            Some(HostToolInstallCommand {
                distro_family: "Arch".into(),
                command: bad.into(),
                alternatives: bad.into(),
            }),
            "",
        ));
        assert_eq!(row.install_command, None, "{bad:?}");
        assert_eq!(row.alternatives.as_deref(), Some(bad), "{bad:?}");
        assert_eq!(row.install_distro_family.as_deref(), Some("Arch"));
    }
    let blank = HostToolRow::from(&tool(
        Some(HostToolInstallCommand {
            distro_family: "Arch".into(),
            command: "sudo pacman -S gamescope".into(),
            alternatives: " \t ".into(),
        }),
        "",
    ));
    assert_eq!(
        blank.install_command.as_deref(),
        Some("sudo pacman -S gamescope")
    );
    assert_eq!(blank.alternatives, None);
}

#[test]
fn a_command_is_trimmed_before_its_characters_are_checked() {
    for (raw, kept) in [
        ("sudo pacman -S gamescope\n", "sudo pacman -S gamescope"),
        ("\tflatpak install x", "flatpak install x"),
        (
            "\r\n  pipx install umu-launcher \r\n",
            "pipx install umu-launcher",
        ),
    ] {
        let row = HostToolRow::from(&tool(
            Some(HostToolInstallCommand {
                distro_family: "Arch".into(),
                command: raw.into(),
                alternatives: String::new(),
            }),
            "",
        ));
        assert_eq!(row.install_command.as_deref(), Some(kept), "{raw:?}");
    }
    let row = HostToolRow::from(&tool(
        Some(HostToolInstallCommand {
            distro_family: "Arch".into(),
            command: " a\nb ".into(),
            alternatives: String::new(),
        }),
        "",
    ));
    assert_eq!(
        row.install_command, None,
        "an inner newline is still refused"
    );
}

#[test]
fn a_check_message_and_remediation_have_unsafe_characters_replaced() {
    // Core formats the catalog's umu command into the remediation, so a
    // user-override catalog can put a newline there.
    let check = ReadinessCheck::from(&HealthIssue {
        field: "umu_run".into(),
        path: String::new(),
        message: "umu-run\nis missing\u{202E}\u{061C}\u{2060}".into(),
        remediation: "Install it: pipx install umu-launcher\nrm -rf ~".into(),
        severity: HealthIssueSeverity::Warning,
    });
    assert_eq!(check.message, "umu-run is missing   ");
    assert_eq!(
        check.remediation.as_deref(),
        Some("Install it: pipx install umu-launcher rm -rf ~")
    );
    let only_controls = ReadinessCheck::from(&issue(HealthIssueSeverity::Info, "\n\r"));
    assert_eq!(only_controls.remediation, None);
}

#[test]
fn a_umu_install_command_with_an_unsafe_character_is_dropped() {
    for bad in ["pipx install umu-launcher\nbad", "pipx install\u{2066} umu"] {
        let guidance = UmuGuidance::from(&UmuInstallGuidance {
            install_command: bad.into(),
            docs_url: String::new(),
            description: "umu".into(),
        });
        assert_eq!(guidance.install_command, None, "{bad:?}");
    }
    let guidance = UmuGuidance::from(&UmuInstallGuidance {
        install_command: "pipx install umu-launcher\nbad".into(),
        docs_url: "https://example.test/umu".into(),
        description: "umu".into(),
    });
    assert_eq!(guidance.install_command, None);
    assert_eq!(
        guidance.docs_url.as_deref(),
        Some("https://example.test/umu")
    );
}
