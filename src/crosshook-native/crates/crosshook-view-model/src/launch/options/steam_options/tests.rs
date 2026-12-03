use super::*;
use crate::testing::Script;
use crate::ServiceErrorKind;

fn capability(id: &str, unavailable: bool) -> CapabilityStatus {
    CapabilityStatus {
        id: id.into(),
        unavailable,
        rationale: Some(format!("{id} is not installed.")),
        ..CapabilityStatus::default()
    }
}

#[test]
fn advisories_name_each_used_capability_the_host_lacks_in_classic_order() {
    let inputs = SteamAdvisoryInputs {
        gamescope_enabled: true,
        enabled_option_ids: vec!["use_gamemode".into(), "show_mangohud_overlay".into()],
    };
    let caps = [
        capability("gamemode", true),
        capability("mangohud", true),
        capability("gamescope", true),
    ];
    assert_eq!(
        advisories(&inputs, &caps),
        [
            "gamescope is not installed.",
            "mangohud is not installed.",
            "gamemode is not installed."
        ]
    );
    // Available capabilities, unused ones and unknown ones say nothing.
    let caps = [capability("gamescope", false), capability("mangohud", true)];
    let unused = SteamAdvisoryInputs::default();
    assert!(advisories(&unused, &caps).is_empty());
    let only_gamescope = SteamAdvisoryInputs {
        gamescope_enabled: true,
        enabled_option_ids: vec!["use_gamemode".into()],
    };
    assert!(advisories(&only_gamescope, &caps).is_empty());
}

fn preview(line: &str, advisories: &[&str]) -> Result<SteamPreview, ServiceError> {
    Ok(SteamPreview {
        line: line.into(),
        advisories: advisories.iter().map(|a| (*a).to_owned()).collect(),
    })
}

fn finish(generation: u64, result: Result<SteamPreview, ServiceError>) -> SteamOptionsIntent {
    SteamOptionsIntent::Finish { generation, result }
}

const fn run(generation: u64) -> SteamOptionsEffect {
    SteamOptionsEffect::Preview { generation }
}

#[test]
fn only_the_newest_preview_lands() {
    Script::new(SteamOptionsState::default())
        .step(SteamOptionsIntent::Begin, [run(1)])
        .step(SteamOptionsIntent::Begin, [run(2)])
        .assert_state(|s| {
            assert_eq!(s.preview_text(), GENERATING);
            assert!(s.copyable().is_none() && s.is_loading());
        })
        .step(finish(1, preview("old %command%", &[])), [])
        .assert_state(|s| assert_eq!(s.preview_text(), GENERATING))
        .step(finish(2, preview("PROTON_LOG=1 %command%", &["note"])), [])
        .assert_state(|s| {
            assert_eq!(s.preview_text(), "PROTON_LOG=1 %command%");
            assert_eq!(s.copyable(), Some("PROTON_LOG=1 %command%"));
            assert_eq!(s.advisories(), ["note"]);
        })
        .into_inner();
}

#[test]
fn a_failed_preview_shows_the_dash_and_drops_the_old_advisories() {
    let failed = Err(ServiceError::new(
        ServiceErrorKind::Internal,
        "unknown option",
    ));
    Script::new(SteamOptionsState::default())
        .step(SteamOptionsIntent::Begin, [run(1)])
        .step(
            finish(1, preview("%command%", &["gamescope is not installed."])),
            [],
        )
        .step(SteamOptionsIntent::Begin, [run(2)])
        .step(finish(2, failed), [])
        .assert_state(|s| {
            assert_eq!(s.preview_text(), FAILED_PREVIEW);
            assert_eq!(s.error(), Some("unknown option"));
            assert!(s.copyable().is_none());
            assert!(s.advisories().is_empty());
        })
        // A cleared state drops a late result.
        .step(SteamOptionsIntent::Begin, [run(3)])
        .step(SteamOptionsIntent::Clear, [])
        .step(finish(3, preview("x", &[])), [])
        .assert_state(|s| assert_eq!(s.preview_text(), ""))
        .into_inner();
}

#[test]
fn the_copy_label_holds_its_result_until_its_own_reset() {
    let hold = |token| SteamOptionsEffect::HoldCopyLabel { token };
    let reset = |token| SteamOptionsIntent::ResetCopyLabel { token };
    Script::new(SteamOptionsState::default())
        .assert_state(|s| assert_eq!(s.copy_label().text(), "Copy"))
        .step(SteamOptionsIntent::Copied { ok: true }, [hold(1)])
        .assert_state(|s| assert_eq!(s.copy_label().text(), "Copied"))
        .step(SteamOptionsIntent::Copied { ok: false }, [hold(2)])
        .assert_state(|s| assert_eq!(s.copy_label().text(), "Copy failed"))
        .step(reset(1), [])
        .assert_state(|s| assert_eq!(s.copy_label(), CopyLabel::Failed))
        .step(reset(2), [])
        .assert_state(|s| assert_eq!(s.copy_label(), CopyLabel::Copy))
        // A reset from before a clear keeps a later "Copied".
        .step(SteamOptionsIntent::Copied { ok: true }, [hold(3)])
        .step(SteamOptionsIntent::Clear, [])
        .step(SteamOptionsIntent::Copied { ok: true }, [hold(5)])
        .step(reset(3), [])
        .assert_state(|s| assert_eq!(s.copy_label(), CopyLabel::Copied))
        .step(reset(5), [])
        .assert_state(|s| assert_eq!(s.copy_label(), CopyLabel::Copy))
        .into_inner();
}

#[test]
fn a_blank_rationale_shows_no_advisory() {
    let inputs = SteamAdvisoryInputs {
        gamescope_enabled: true,
        enabled_option_ids: Vec::new(),
    };
    let mut gamescope = capability("gamescope", true);
    gamescope.rationale = Some("  ".into());
    assert!(advisories(&inputs, &[gamescope]).is_empty());
}
