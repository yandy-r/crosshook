//! Fixtures shared by the nag registry's test modules.

use super::*;

pub(super) fn guidance(command: &str) -> InstallGuidance {
    InstallGuidance {
        description: format!("Install {command} on the host."),
        install_command: Some(format!("sudo pacman -S {command}")),
        docs_url: Some("https://example.test/docs".to_owned()),
    }
}

pub(super) fn deck_caveats() -> DeckCaveats {
    DeckCaveats {
        description: "CrossHook works on Steam Deck desktop mode today.".to_owned(),
        items: vec!["Black screen until Shader Pre-Caching completes".to_owned()],
        docs_url: Some("https://github.com/ValveSoftware/gamescope/issues".to_owned()),
    }
}

pub(super) fn tool(id: &str, required: bool, with_guidance: bool) -> ToolNag {
    ToolNag {
        tool_id: id.to_owned(),
        display_name: id.to_uppercase(),
        is_required: required,
        guidance: with_guidance.then(|| guidance(id)),
        docs_url: None,
    }
}

/// What the probe reports for the readiness matrix (`readiness/system.rs`):
/// umu guidance only when umu-run is missing under Flatpak, the caveats only
/// on a Steam Deck. A dismissal is modelled the way the service applies it:
/// the guidance is gone from the result.
pub(super) fn inputs(
    steam_deck: bool,
    umu_missing: bool,
    umu_dismissed: bool,
    deck_dismissed: bool,
) -> NagInputs {
    NagInputs {
        readiness: Readiness {
            checked_at: Some("2026-12-02 10:00".to_owned()),
            umu: (umu_missing && !umu_dismissed).then(|| guidance("umu-launcher")),
            deck_caveats: (steam_deck && !deck_dismissed).then(deck_caveats),
            tools: Vec::new(),
            steam_client: true,
            umu_available: !umu_missing,
        },
        platform: PlatformFacts {
            flatpak: true,
            steam_deck,
            ..PlatformFacts::default()
        },
        persisted_dismissals: BTreeSet::new(),
    }
}

pub(super) fn load(vm: &mut NagRegistry, inputs: NagInputs) {
    let [Effect::Load(id)] = vm.reduce(Intent::Reload)[..] else {
        panic!("expected a probe request");
    };
    vm.reduce(Intent::Loaded(id, Ok(inputs)));
}

pub(super) fn everything(steam_deck: bool, umu_missing: bool) -> NagInputs {
    let mut value = inputs(steam_deck, umu_missing, false, false);
    value.readiness.tools = vec![
        tool("gamescope", true, false),
        tool("mangohud", false, true),
        tool("gamemode", false, false),
    ];
    value
}

pub(super) fn ids(nags: &[Nag]) -> Vec<NagId> {
    nags.iter().map(Nag::id).collect()
}
