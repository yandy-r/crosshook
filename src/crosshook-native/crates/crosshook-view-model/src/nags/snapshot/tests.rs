//! The registry's view of the shared readiness snapshot (YAN-2814).

use super::*;
use crate::nags::DeckCaveats;
use crate::onboarding::ReadinessCheck;

fn check(field: &str, severity: CheckSeverity) -> ReadinessCheck {
    ReadinessCheck {
        field: field.to_owned(),
        path: String::new(),
        message: String::new(),
        severity,
        remediation: None,
    }
}

fn row(id: &str, available: bool, required: bool) -> HostToolRow {
    HostToolRow {
        tool_id: id.to_owned(),
        display_name: id.to_uppercase(),
        category: "runtime".to_owned(),
        is_available: available,
        is_required: required,
        install_distro_family: None,
        install_command: None,
        alternatives: None,
        docs_url: None,
    }
}

fn hinted(id: &str, command: Option<&str>, alternatives: Option<&str>) -> HostToolRow {
    HostToolRow {
        install_distro_family: Some("Arch".to_owned()),
        install_command: command.map(str::to_owned),
        alternatives: alternatives.map(str::to_owned),
        docs_url: Some(format!("https://example.test/{id}")),
        ..row(id, false, false)
    }
}

fn snapshot() -> ReadinessSnapshot {
    ReadinessSnapshot {
        checks: vec![
            check("steam_installed", CheckSeverity::Info),
            check("umu_run_available", CheckSeverity::Warning),
            check("proton_available", CheckSeverity::Error),
        ],
        tools: vec![
            row("gamescope", true, true),
            hinted("winetricks", None, None),
            hinted(
                "mangohud",
                Some("flatpak install mangohud"),
                Some("Or build it."),
            ),
            row("gamemode", false, true),
        ],
        umu_guidance: Some(UmuGuidance {
            install_command: Some("sudo pacman -S umu-launcher".to_owned()),
            docs_url: Some("https://example.test/umu".to_owned()),
            description: "Improved runtime bootstrapping".to_owned(),
        }),
        deck_caveats: Some(DeckCaveats {
            description: "Deck".to_owned(),
            items: vec!["one".to_owned()],
            docs_url: None,
        }),
        checked_at: Some("2026-12-02 10:00".to_owned()),
        ..ReadinessSnapshot::default()
    }
}

#[test]
fn the_registry_reads_the_missing_tools_and_the_found_rows() {
    let readiness = Readiness::from(&snapshot());
    assert_eq!(readiness.checked_at.as_deref(), Some("2026-12-02 10:00"));
    assert!(readiness.steam_client, "an Info row means found");
    assert!(!readiness.umu_available, "a Warning row means missing");
    assert_eq!(readiness.deck_caveats, snapshot().deck_caveats);
    let ids: Vec<&str> = readiness.tools.iter().map(|t| t.tool_id.as_str()).collect();
    assert_eq!(
        ids,
        ["winetricks", "mangohud", "gamemode"],
        "only the missing tools, in catalog order"
    );
    assert!(readiness.tools[2].is_required);
    assert_eq!(readiness.tools[2].display_name, "GAMEMODE");
    assert_eq!(readiness.tools[2].guidance, None, "no install hint");

    let umu = readiness.umu.expect("umu guidance");
    assert_eq!(umu.description, "Improved runtime bootstrapping");
    assert_eq!(
        umu.install_command.as_deref(),
        Some("sudo pacman -S umu-launcher")
    );
    assert_eq!(umu.docs_url.as_deref(), Some("https://example.test/umu"));
}

#[test]
fn a_tool_hint_without_text_still_gives_guidance_with_the_fixed_sentence() {
    let readiness = Readiness::from(&snapshot());
    let winetricks = readiness.tools[0].guidance.as_ref().expect("a hint");
    assert_eq!(winetricks.description, "Install WINETRICKS on the host.");
    assert_eq!(winetricks.install_command, None);
    assert_eq!(
        winetricks.docs_url.as_deref(),
        Some("https://example.test/winetricks")
    );
    let mangohud = readiness.tools[1].guidance.as_ref().expect("a hint");
    assert_eq!(
        mangohud.description, "Or build it.",
        "the catalog's own text"
    );
    assert_eq!(
        mangohud.install_command.as_deref(),
        Some("flatpak install mangohud")
    );
}

#[test]
fn a_tool_without_an_install_hint_keeps_its_docs_link() {
    // YAN-2813: no command for the host's distro, but the catalog links its
    // docs, so the banner can still offer Open documentation.
    let mut snapshot = snapshot();
    snapshot.tools[3].docs_url = Some("https://example.test/gamemode".to_owned());
    let readiness = Readiness::from(&snapshot);
    let gamemode = &readiness.tools[2];
    assert_eq!(gamemode.guidance, None, "no install hint");
    assert_eq!(
        gamemode.docs_url.as_deref(),
        Some("https://example.test/gamemode")
    );
    // With a hint, the nag and its guidance carry the same link.
    let winetricks = &readiness.tools[0];
    assert_eq!(
        winetricks.docs_url,
        winetricks
            .guidance
            .as_ref()
            .and_then(|g| g.docs_url.clone())
    );
}

#[test]
fn absent_probe_rows_mean_not_found() {
    let readiness = Readiness::from(&ReadinessSnapshot::default());
    assert_eq!(readiness, Readiness::default());
}

/// Marks prose and offers only commands without a space, so the test sees
/// where each hook applies.
struct Marked;

impl GuidanceText for Marked {
    fn prose(&self, text: &str) -> String {
        format!("<{text}>")
    }

    fn command(&self, command: &str) -> Option<String> {
        (!command.contains(' ')).then(|| command.to_owned())
    }
}

#[test]
fn the_banner_text_hooks_apply_to_descriptions_names_and_commands() {
    let mut source = snapshot();
    source.tools[2].install_command = Some("mangohud-install".to_owned());
    let readiness = Readiness::from_snapshot(&source, &Marked);
    let umu = readiness.umu.expect("umu");
    assert_eq!(umu.description, "<Improved runtime bootstrapping>");
    assert_eq!(umu.install_command, None, "the hook refused it");
    let winetricks = readiness.tools[0].guidance.as_ref().expect("hint");
    assert_eq!(
        winetricks.description, "Install <WINETRICKS> on the host.",
        "only the catalog's name goes through the prose hook"
    );
    let mangohud = readiness.tools[1].guidance.as_ref().expect("hint");
    assert_eq!(mangohud.description, "<Or build it.>");
    assert_eq!(
        mangohud.install_command.as_deref(),
        Some("mangohud-install")
    );
    assert_eq!(
        readiness.tools[0].display_name, "WINETRICKS",
        "the name itself is kept for the view to render"
    );
    assert_eq!(
        readiness.deck_caveats, source.deck_caveats,
        "caveats as given"
    );
}
