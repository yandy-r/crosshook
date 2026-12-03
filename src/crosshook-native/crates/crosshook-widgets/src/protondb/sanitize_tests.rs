//! Untrusted ProtonDB text in every field the card and the confirmation dialog draw: each is
//! flattened to one line, and the raw string (a bidi override and a newline in every field) is
//! never drawn.

use crosshook_view_model::launch::options::protondb::{
    format_tier_label, supporting_text, CacheInfo, CatalogSuggestion, EnvConflict, EnvSuggestion,
    EnvVarSuggestion, LaunchOptionText, LookupResult, LookupState, Note, ProtonDbIntent,
    RecommendationGroup, Snapshot, SuggestionSet, SuggestionStatus,
};
use crosshook_view_model::ViewModel as _;
use gpui::TestAppContext;

use super::tests::{guidance, open_view, Mode};
use crate::form::tests::drawn;
use crate::text::one_line;

/// `label` with a bidi override and a newline in the middle, as a hostile server would send it.
fn hostile(label: &str) -> String {
    format!("{label}\u{202e}\nend")
}

/// Whether the last frame drew an element with debug selector `selector`.
fn seen(cx: &mut gpui::VisualTestContext, selector: String) -> bool {
    drawn(cx, Box::leak(selector.into_boxed_str()))
}

#[gpui::test]
fn every_untrusted_field_is_drawn_flattened_and_never_raw(cx: &mut TestAppContext) {
    let h = hostile;
    let group = RecommendationGroup {
        group_id: "g".into(),
        title: h("title"),
        summary: h("summary"),
        notes: vec![Note {
            text: h("note"),
            source_label: h("note source"),
        }],
        env_vars: vec![EnvSuggestion {
            key: h("KEY"),
            value: h("value"),
            source_label: h("env source"),
            supporting_report_count: Some(2),
        }],
        launch_options: vec![LaunchOptionText {
            text: h("launch"),
            source_label: h("launch source"),
            supporting_report_count: None,
        }],
    };
    let lookup = LookupResult {
        state: LookupState::Ready,
        cache: Some(CacheInfo {
            fetched_at: "2026-12-01T11:00:00Z".into(),
            from_cache: false,
        }),
        snapshot: Some(Snapshot {
            tier: h("tier"),
            best_reported_tier: Some(h("best")),
            trending_tier: Some(h("trend")),
            confidence: Some(h("confidence")),
            groups: vec![group],
            ..Snapshot::default()
        }),
    };
    let suggestions = SuggestionSet {
        catalog: vec![CatalogSuggestion {
            entry_id: "opt".into(),
            label: h("catalog label"),
            description: h("catalog description"),
            status: SuggestionStatus::New,
            supporting_report_count: 1,
        }],
        env_vars: vec![EnvVarSuggestion {
            key: h("SUGGESTED"),
            value: h("suggested value"),
            status: SuggestionStatus::New,
            supporting_report_count: 1,
        }],
        ..SuggestionSet::default()
    };
    let mut state = guidance(lookup, suggestions);
    let session = state.session();
    state.reduce(ProtonDbIntent::Applied {
        session,
        message: h("status"),
    });
    state.reduce(ProtonDbIntent::AcceptFinished {
        session,
        result: Err(h("accept error")),
    });
    let (view, cx, _) = open_view(state, Mode::Full, true, cx);
    let trainer = h("trainer");
    view.update(cx, |v, cx| {
        v.trainer = trainer.clone();
        cx.notify();
    });
    cx.run_until_parked();

    // (flattened text as drawn, raw text in the same drawn form) per field.
    let tier = |raw: &str| one_line(&format_tier_label(raw), 40);
    let summary = |label: &str, raw: &str| {
        (
            format!("{label}: {}", one_line(raw, 60)),
            format!("{label}: {raw}"),
        )
    };
    let line = |raw: &str| (one_line(raw, 240), raw.to_owned());
    let prefixed = |prefix: &str, raw: &str| {
        (
            format!("{prefix}{}", one_line(raw, 240)),
            format!("{prefix}{raw}"),
        )
    };
    let checks = [
        (
            format!("pill:{}", tier(&h("tier"))),
            format!("pill:{}", format_tier_label(&h("tier"))),
        ),
        summary("Confidence", &h("confidence")),
        (
            format!("Best reported: {}", tier(&h("best"))),
            format!("Best reported: {}", format_tier_label(&h("best"))),
        ),
        (
            format!("Trending: {}", tier(&h("trend"))),
            format!("Trending: {}", format_tier_label(&h("trend"))),
        ),
        summary("Trainer version", &trainer),
        line(&h("title")),
        line(&h("summary")),
        line(&h("note")),
        line(&h("note source")),
        (
            format!(
                "code:{}={}",
                one_line(&h("KEY"), 240),
                one_line(&h("value"), 240)
            ),
            format!("code:{}={}", h("KEY"), h("value")),
        ),
        line(&supporting_text(&h("env source"), Some(2))),
        prefixed("code:", &h("launch")),
        line(&h("launch source")),
        line(&h("catalog label")),
        line(&format!("{} • 1 report", h("catalog description"))),
        (
            format!(
                "code:{}={}",
                one_line(&h("SUGGESTED"), 240),
                one_line(&h("suggested value"), 240)
            ),
            format!("code:{}={}", h("SUGGESTED"), h("suggested value")),
        ),
        prefixed("status:", &h("status")),
        prefixed("alert:", &h("accept error")),
    ];
    for (flat, raw) in checks {
        assert!(seen(cx, flat.clone()), "flattened text not drawn: {flat:?}");
        assert!(!seen(cx, raw.clone()), "raw text drawn: {raw:?}");
    }
}

#[gpui::test]
fn the_dialog_draws_conflict_keys_and_values_flattened(cx: &mut TestAppContext) {
    // The dialog's own copy of the same rule: the key, the current and the suggested value.
    let conflict = EnvConflict {
        key: hostile("KEY"),
        current: hostile("current"),
        suggested: hostile("suggested"),
    };
    let flat = (
        format!("code:{}", one_line(&conflict.key, 240)),
        format!("Current: {}", one_line(&conflict.current, 240)),
        format!("Suggested: {}", one_line(&conflict.suggested, 240)),
    );
    let raw = (
        format!("code:{}", conflict.key),
        format!("Current: {}", conflict.current),
        format!("Suggested: {}", conflict.suggested),
    );
    let (_view, cx, _dialog) = super::overwrite_tests::open_dialog_with(vec![conflict], cx);
    for (flat, raw) in [(flat.0, raw.0), (flat.1, raw.1), (flat.2, raw.2)] {
        assert!(seen(cx, flat.clone()), "{flat:?}");
        assert!(!seen(cx, raw.clone()), "{raw:?}");
    }
}
