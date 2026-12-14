use super::*;
use crate::launch::preview::{
    PreviewTrainer, PreviewValidation, ProtonSetup, Severity, ValidationIssue,
};
use crate::launch::validation_map::node_for_code;

/// A fully resolved `proton_run` preview with a trainer and no issues.
fn ready_preview() -> LaunchPreview {
    LaunchPreview {
        resolved_method: LaunchMethod::ProtonRun,
        validation: PreviewValidation::default(),
        environment: Some(Vec::new()),
        cleared_variables: Vec::new(),
        wrappers: None,
        wrapper_details: None,
        effective_command: Some("/compat/proton run /games/synthetic-quest/game.exe".to_owned()),
        directives_error: None,
        steam_launch_options: None,
        proton_setup: Some(ProtonSetup {
            wine_prefix_path: "/prefixes/synthetic-quest".to_owned(),
            proton_executable: "/compat/proton".to_owned(),
        }),
        game_executable: "/games/synthetic-quest/game.exe".to_owned(),
        game_executable_name: "game.exe".to_owned(),
        trainer: Some(PreviewTrainer {
            path: "/trainers/synthetic.exe".to_owned(),
        }),
        umu_decision: None,
    }
}

fn derive(preview: &LaunchPreview) -> Vec<PipelineNode> {
    derive_pipeline(
        LaunchMethod::ProtonRun,
        None,
        Some(preview),
        LaunchPhase::Idle,
        &[],
    )
}

#[test]
fn warning_severity_issues_do_not_produce_error_nodes() {
    let mut preview = ready_preview();
    preview.validation.issues = vec![
        ValidationIssue {
            message: "Prefix directory does not exist yet".to_owned(),
            severity: Severity::Warning,
            code: Some("runtime_prefix_missing".to_owned()),
        },
        ValidationIssue {
            message: "Something worth a look".to_owned(),
            severity: Severity::Warning,
            code: None,
        },
    ];
    assert_eq!(
        node_for_code(Some("runtime_prefix_missing")),
        PipelineNodeId::WinePrefix,
        "the coded warning targets the prefix node"
    );

    let nodes = derive(&preview);
    let ids: Vec<_> = nodes.iter().map(|n| n.id).collect();
    assert_eq!(ids, method_nodes(LaunchMethod::ProtonRun));
    assert!(
        nodes
            .iter()
            .all(|n| n.status == PipelineNodeStatus::Configured),
        "warnings never promote a node to Error: {nodes:?}"
    );

    // Contrast: the same issues as fatal do block the prefix node and the launch.
    for issue in &mut preview.validation.issues {
        issue.severity = Severity::Fatal;
    }
    let blocked = derive(&preview);
    let status = |id| blocked.iter().find(|n| n.id == id).map(|n| n.status);
    assert_eq!(
        status(PipelineNodeId::WinePrefix),
        Some(PipelineNodeStatus::Error)
    );
    assert_eq!(
        status(PipelineNodeId::Launch),
        Some(PipelineNodeStatus::Error)
    );
}
