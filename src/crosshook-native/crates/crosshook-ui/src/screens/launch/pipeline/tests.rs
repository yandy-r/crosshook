//! Pipeline presentation rules and the motion gate.

use crosshook_view_model::launch::{
    PipelineNode, PipelineNodeId as Id, PipelineNodeStatus as S, PipelineTone,
};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::theme::{ColorToken, Theme, ThemeOptions};
use gpui::TestAppContext;

use super::*;

fn node(id: Id, status: S, detail: Option<&str>) -> PipelineNode {
    PipelineNode {
        id,
        status,
        detail: detail.map(str::to_owned),
        tone: None,
    }
}

#[test]
fn statuses_map_to_classic_icons_labels_and_tokens() {
    assert_eq!(status_icon(S::Configured), Icon::Check);
    assert_eq!(status_icon(S::Complete), Icon::Check);
    assert_eq!(status_icon(S::NotConfigured), Icon::Minus);
    assert_eq!(status_icon(S::Error), Icon::X);
    assert_eq!(status_icon(S::Active), Icon::Dot);
    assert_eq!(status_label(S::Complete), "Done");
    assert_eq!(status_color(S::Active, None), ColorToken::Accent);
    assert_eq!(
        status_color(S::Active, Some(PipelineTone::Waiting)),
        ColorToken::Warning
    );
    assert_eq!(status_color(S::Error, None), ColorToken::Danger);
    assert_eq!(status_color(S::NotConfigured, None), ColorToken::TextSubtle);
}

#[test]
fn the_current_step_prefers_active_then_first_issue_then_launch() {
    let mut nodes = vec![
        node(Id::Game, S::Configured, None),
        node(Id::Proton, S::NotConfigured, None),
        node(Id::Launch, S::NotConfigured, None),
    ];
    assert_eq!(current_step(&nodes), Some(1));
    nodes[1].status = S::Configured;
    assert_eq!(current_step(&nodes), Some(2));
    nodes[0].status = S::Active;
    assert_eq!(current_step(&nodes), Some(0));
    assert_eq!(current_step(&[]), None);
}

#[test]
fn the_announcement_lists_issues_or_says_all_configured() {
    let ready = [node(Id::Game, S::Configured, Some("game.exe"))];
    assert_eq!(announcement(&ready), "All pipeline steps configured.");
    let issues = [
        node(Id::Game, S::Error, Some("Missing")),
        node(Id::WinePrefix, S::NotConfigured, None),
    ];
    assert_eq!(
        announcement(&issues),
        "Game: Missing. Wine Prefix: Not configured."
    );
}

fn theme(reduced_motion: bool) -> Theme {
    Theme::new(ThemeOptions {
        reduced_motion,
        ..ThemeOptions::default()
    })
}

#[gpui::test]
fn the_pulse_runs_only_while_launching_with_motion_allowed(cx: &mut TestAppContext) {
    assert!(cx
        .update(|cx| motion::pulse(&theme(false), true, cx))
        .is_some());
    assert!(cx
        .update(|cx| motion::pulse(&theme(false), false, cx))
        .is_none());
    assert!(cx
        .update(|cx| motion::pulse(&theme(true), true, cx))
        .is_none());
    cx.update(|cx| cx.set_reduce_motion(true));
    assert!(cx
        .update(|cx| motion::pulse(&theme(false), true, cx))
        .is_none());
}
