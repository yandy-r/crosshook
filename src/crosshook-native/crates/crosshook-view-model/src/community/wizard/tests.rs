use super::*;
use crate::launch::preview::ValidationIssue;
use crate::profile::editor::{Discovery, DiscoveryState};
use crate::testing::Script;

const NEXT: Intent = Intent::Next {
    ready: true,
    can_resolve: true,
};

fn validation(severity: Severity) -> PreviewValidation {
    PreviewValidation {
        issues: vec![ValidationIssue {
            message: "Review game executable".into(),
            severity,
            code: None,
        }],
    }
}

fn resolved() -> Resolution {
    let found = Discovery {
        state: DiscoveryState::Found,
        value: "42".into(),
    };
    Resolution {
        fields_applied: 2,
        report: AutoPopulateResult {
            app_id: found.clone(),
            compatdata_path: found.clone(),
            proton_path: found,
            diagnostics: Vec::new(),
            manual_hints: Vec::new(),
        },
    }
}

#[test]
fn the_five_steps_block_fatal_results_and_accept_warnings() {
    let _ = Script::new(Wizard::default())
        .step(NEXT, [Effect::Resolve])
        .assert_state(|wizard| assert_eq!(wizard.step, Step::Resolve))
        .step(NEXT, [])
        .step(Intent::Resolved(Ok(resolved())), [])
        .step(NEXT, [])
        .assert_state(|wizard| assert_eq!(wizard.step, Step::Adjust))
        .step(NEXT, [Effect::Validate])
        .step(Intent::Validated(Ok(validation(Severity::Fatal))), [])
        .step(NEXT, [])
        .assert_state(|wizard| assert_eq!(wizard.step, Step::Validate))
        .step(Intent::Validate, [Effect::Validate])
        .step(Intent::Validated(Ok(validation(Severity::Warning))), [])
        .step(NEXT, [])
        .assert_state(|wizard| assert_eq!(wizard.step, Step::Summary))
        .step(Intent::Save, [Effect::Save])
        .step(Intent::Cancel, [])
        .step(Intent::Saved(Ok(())), [Effect::Close]);
}

#[test]
fn missing_executable_skips_automatic_resolution_and_cancel_closes() {
    let _ = Script::new(Wizard::default())
        .step(
            Intent::Next {
                ready: false,
                can_resolve: false,
            },
            [],
        )
        .assert_state(|wizard| assert_eq!(wizard.step, Step::Details))
        .step(
            Intent::Next {
                ready: true,
                can_resolve: false,
            },
            [],
        )
        .assert_state(|wizard| assert_eq!(wizard.step, Step::Resolve))
        .step(Intent::Cancel, [Effect::Close]);
}
