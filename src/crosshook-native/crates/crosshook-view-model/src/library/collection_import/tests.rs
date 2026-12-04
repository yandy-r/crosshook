use super::*;

fn review() -> ImportReview {
    ImportReview {
        name: "Imported".into(),
        description: Some("  from a file ".into()),
        matched: vec![("alpha".into(), "Alpha".into())],
        ambiguous: vec![AmbiguousEntry {
            label: "Twin".into(),
            steam_app_id: "1".into(),
            candidates: vec![
                ImportCandidate {
                    profile: "beta".into(),
                    label: "beta — Twin".into(),
                },
                ImportCandidate {
                    profile: "gamma".into(),
                    label: "gamma — Twin".into(),
                },
            ],
        }],
        unmatched: vec!["Missing".into()],
        defaults: vec!["method = \"proton_run\"".into()],
    }
}

#[test]
fn a_fresh_draft_takes_the_files_name_and_leaves_entries_unanswered() {
    let draft = ImportDraft::from_review(&review());
    assert_eq!(draft.name, "Imported");
    assert_eq!(draft.description, "from a file");
    assert_eq!(draft.picks, [Pick::Unset]);
    assert!(!draft.ready(&review()), "an unanswered entry blocks Import");
}

#[test]
fn import_needs_a_name_and_every_answer() {
    let review = review();
    let mut draft = ImportDraft::from_review(&review);
    draft.picks[0] = Pick::Skip;
    assert!(draft.ready(&review));
    draft.name = "   ".into();
    assert!(!draft.ready(&review));
    draft.name = "x".into();
    draft.picks.clear();
    assert!(!draft.ready(&review), "a wrong answer count blocks Import");
}

#[test]
fn resolutions_name_the_chosen_candidates() {
    let review = review();
    let mut draft = ImportDraft::from_review(&review);
    draft.picks[0] = Pick::Profile(1);
    assert_eq!(draft.resolutions(&review), [Some("gamma".to_owned())]);
    draft.picks[0] = Pick::Skip;
    assert_eq!(draft.resolutions(&review), [None]);
    draft.picks[0] = Pick::Profile(9);
    assert_eq!(
        draft.resolutions(&review),
        [None],
        "an out-of-range pick adds nobody"
    );
}

#[test]
fn a_blank_description_is_none() {
    let mut draft = ImportDraft::from_review(&review());
    assert_eq!(draft.description(), Some("from a file".to_owned()));
    draft.description = "  ".into();
    assert_eq!(draft.description(), None);
}

#[test]
fn the_summary_counts_and_flags_defaults() {
    let mut review = review();
    assert_eq!(
        summary(&review),
        [
            "Matched: 1",
            "Ambiguous: 1",
            "Unmatched: 1",
            "Defaults: included"
        ]
    );
    review.defaults.clear();
    assert_eq!(summary(&review)[3], "Defaults: none");
}

#[test]
fn a_taken_name_is_reported_ignoring_case_and_blanks() {
    let existing = vec!["RPGs".to_owned()];
    assert_eq!(
        name_taken(" rpgs ", &existing),
        Some("A collection named \"rpgs\" already exists.".to_owned())
    );
    assert_eq!(name_taken("Racing", &existing), None);
}
