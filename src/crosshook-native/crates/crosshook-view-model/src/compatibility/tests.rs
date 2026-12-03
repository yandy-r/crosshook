use super::*;
use crate::testing::Script;
use crate::ServiceErrorKind;

fn report(game: &str, trainer: &str, tags: &[&str]) -> Report {
    Report {
        id: format!("tap::{game}.json"),
        tap_url: "https://example.invalid/tap.git".into(),
        relative_path: format!("{game}.json"),
        game: game.into(),
        trainer: trainer.into(),
        platform_tags: tags.iter().map(|tag| (*tag).into()).collect(),
        ..Report::default()
    }
}

fn reports() -> Vec<Report> {
    vec![
        report("Elden Ring", "Cheat Engine", &["Linux", "steam-deck"]),
        report("Hades", "FLiNG", &["linux"]),
        report("Hollow Knight", "Cheat Engine", &[]),
    ]
}

fn failure() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Io, "community index unreadable")
}

fn query(game: &str, trainer: &str, platform: &str) -> Query {
    Query {
        game: game.into(),
        trainer: trainer.into(),
        platform: platform.into(),
    }
}

fn loaded() -> Script<CompatibilityViewModel> {
    Script::new(CompatibilityViewModel::default())
        .step(Intent::Load, [Effect::FetchReports])
        .step(Intent::Loaded(Ok(reports())), [])
}

#[test]
fn results_follow_loading_then_error_then_empty_then_cards() {
    let _ = Script::new(CompatibilityViewModel::default())
        .assert_state(|vm| assert_eq!(vm.results(), Results::Empty))
        .step(Intent::Load, [Effect::FetchReports])
        .assert_state(|vm| assert_eq!(vm.results(), Results::Loading))
        .step(Intent::Loaded(Err(failure())), [])
        .assert_state(|vm| {
            assert_eq!(vm.results(), Results::Failed("community index unreadable"));
        })
        .step(Intent::Load, [Effect::FetchReports])
        .assert_state(|vm| {
            assert_eq!(
                vm.results(),
                Results::Loading,
                "loading wins over the error"
            );
        })
        .step(Intent::Loaded(Ok(Vec::new())), [])
        .assert_state(|vm| assert_eq!(vm.results(), Results::Empty))
        .step(Intent::Load, [Effect::FetchReports])
        .step(Intent::Loaded(Ok(reports())), [])
        .assert_state(|vm| assert_eq!(vm.results(), Results::Cards));
}

#[test]
fn the_status_pill_reads_loading_error_count_or_nothing_indexed() {
    let _ = Script::new(CompatibilityViewModel::default())
        .assert_state(|vm| assert_eq!(vm.trainer_status(), "No trainer reports indexed yet"))
        .step(Intent::Load, [Effect::FetchReports])
        .assert_state(|vm| assert_eq!(vm.trainer_status(), "Syncing trainer reports"))
        .step(Intent::Loaded(Err(failure())), [])
        .assert_state(|vm| assert_eq!(vm.trainer_status(), "Trainer data has inline errors"))
        .step(Intent::Load, [Effect::FetchReports])
        .step(Intent::Loaded(Ok(vec![report("Hades", "FLiNG", &[])])), [])
        .assert_state(|vm| assert_eq!(vm.trainer_status(), "1 trainer report indexed"))
        .step(Intent::Load, [Effect::FetchReports])
        .step(Intent::Loaded(Ok(reports())), [])
        .assert_state(|vm| assert_eq!(vm.trainer_status(), "3 trainer reports indexed"));
}

#[test]
fn a_blank_query_shows_every_report_without_a_filter_pass() {
    let _ = loaded().assert_state(|vm| {
        assert_eq!(vm.visible().as_slice(), &[0, 1, 2]);
        assert_eq!(vm.count_line(), "3 of 3 entries");
    });
}

#[test]
fn typing_stores_the_text_and_asks_for_one_background_pass() {
    let _ = loaded()
        .step(
            Intent::SetGame("hol".into()),
            [Effect::Filter {
                generation: 2,
                query: query("hol", "", ""),
            }],
        )
        .assert_state(|vm| {
            assert_eq!(vm.query().game, "hol");
            assert_eq!(
                vm.visible().as_slice(),
                &[0, 1, 2],
                "the previous result stays until the pass answers"
            );
        })
        .step(Intent::SetGame("hol".into()), [])
        .step(
            Intent::Filtered {
                generation: 2,
                indices: vec![2],
            },
            [],
        )
        .assert_state(|vm| {
            assert_eq!(vm.visible().as_slice(), &[2]);
            assert_eq!(vm.count_line(), "1 of 3 entries");
        });
}

#[test]
fn a_stale_pass_is_dropped() {
    let _ = loaded()
        .step(
            Intent::SetGame("h".into()),
            [Effect::Filter {
                generation: 2,
                query: query("h", "", ""),
            }],
        )
        .step(
            Intent::SetTrainer("fling".into()),
            [Effect::Filter {
                generation: 3,
                query: query("h", "fling", ""),
            }],
        )
        .step(
            Intent::Filtered {
                generation: 2,
                indices: vec![1, 2],
            },
            [],
        )
        .assert_state(|vm| assert_eq!(vm.visible().as_slice(), &[0, 1, 2]))
        .step(
            Intent::Filtered {
                generation: 3,
                indices: vec![1],
            },
            [],
        )
        .assert_state(|vm| assert_eq!(vm.visible().as_slice(), &[1]));
}

#[test]
fn clearing_the_filters_restores_every_report_and_drops_a_pass_in_flight() {
    let _ = loaded()
        .step(
            Intent::SetGame("zzz".into()),
            [Effect::Filter {
                generation: 2,
                query: query("zzz", "", ""),
            }],
        )
        .step(
            Intent::Filtered {
                generation: 2,
                indices: vec![],
            },
            [],
        )
        .assert_state(|vm| assert_eq!(vm.results(), Results::Empty))
        .step(
            Intent::SetGame("zz".into()),
            [Effect::Filter {
                generation: 3,
                query: query("zz", "", ""),
            }],
        )
        .step(Intent::SetGame("  ".into()), [])
        .assert_state(|vm| assert_eq!(vm.visible().as_slice(), &[0, 1, 2]))
        .step(
            Intent::Filtered {
                generation: 3,
                indices: vec![],
            },
            [],
        )
        .assert_state(|vm| assert_eq!(vm.visible().len(), 3));
}

#[test]
fn new_reports_are_filtered_by_the_text_already_typed() {
    let _ = loaded()
        .step(
            Intent::SetTrainer("fling".into()),
            [Effect::Filter {
                generation: 2,
                query: query("", "fling", ""),
            }],
        )
        .step(
            Intent::Filtered {
                generation: 2,
                indices: vec![1],
            },
            [],
        )
        .step(Intent::Resync, [Effect::FetchReports])
        .step(
            Intent::Loaded(Ok(vec![report("Hades", "FLiNG", &[])])),
            [Effect::Filter {
                generation: 3,
                query: query("", "fling", ""),
            }],
        )
        .assert_state(|vm| {
            assert!(
                vm.visible().is_empty(),
                "a stale position past the end is dropped"
            );
        })
        .step(
            Intent::Filtered {
                generation: 3,
                indices: vec![0],
            },
            [],
        )
        .assert_state(|vm| assert_eq!(vm.visible().as_slice(), &[0]));
}

#[test]
fn the_filter_trims_ignores_case_and_matches_any_platform_tag() {
    let index = SearchIndex::new(&reports());
    assert_eq!(index.len(), 3);
    assert_eq!(index.filter(&query("  ELDEN ", "", "")), [0]);
    assert_eq!(index.filter(&query("", "cheat", "")), [0, 2]);
    assert_eq!(index.filter(&query("", "", "DECK")), [0], "any tag matches");
    assert_eq!(index.filter(&query("", "", "linux")), [0, 1]);
    assert_eq!(index.filter(&query("h", "cheat", "")), [2]);
    assert_eq!(index.filter(&query("", "", "")), [0, 1, 2]);
    assert_eq!(index.filter(&query("nothing", "", "")), Vec::<usize>::new());
    assert!(SearchIndex::default().is_empty());
}

#[test]
fn suggestions_are_unique_trimmed_and_sorted_without_regard_to_case() {
    let mut all = reports();
    all.push(report(" hades ", "fling", &["Linux", " "]));
    all.push(report("Hades", "FLiNG", &["linux"]));
    let options = Options::of(&all);
    assert_eq!(
        options.games,
        ["Elden Ring", "Hades", "hades", "Hollow Knight"]
    );
    assert_eq!(options.trainers, ["Cheat Engine", "FLiNG", "fling"]);
    assert_eq!(options.platforms, ["Linux", "linux", "steam-deck"]);
}

#[test]
fn the_source_line_previews_the_tap_and_path_and_any_for_nothing() {
    assert_eq!(
        report("Hades", "FLiNG", &[]).source_line(),
        "https://example.invalid/tap.git +1"
    );
    assert_eq!(select_preview(&[]), "Any");
    assert_eq!(select_preview(&["only"]), "only");
    assert_eq!(select_preview(&["a", "b", "c"]), "a +2");
}

#[test]
fn ratings_and_trainer_lines_read_like_classic() {
    let labels: Vec<_> = [
        Rating::Unknown,
        Rating::Broken,
        Rating::Partial,
        Rating::Working,
        Rating::Platinum,
    ]
    .map(Rating::label)
    .into();
    assert_eq!(
        labels,
        ["Unknown", "Broken", "Partial", "Working", "Platinum"]
    );
    let mut entry = report("Hades", "FLiNG", &[]);
    assert_eq!(entry.trainer_line(), "FLiNG");
    entry.trainer_version = Some("1.2".into());
    assert_eq!(entry.trainer_line(), "FLiNG • 1.2");
}

#[test]
fn switching_tabs_keeps_the_filters_and_the_results() {
    let _ = loaded()
        .step(
            Intent::SetGame("hades".into()),
            [Effect::Filter {
                generation: 2,
                query: query("hades", "", ""),
            }],
        )
        .step(
            Intent::Filtered {
                generation: 2,
                indices: vec![1],
            },
            [],
        )
        .step(Intent::SelectTab(Tab::Proton), [])
        .assert_state(|vm| assert_eq!(vm.tab(), Tab::Proton))
        .step(Intent::SelectTab(Tab::Trainer), [])
        .assert_state(|vm| {
            assert_eq!(vm.tab(), Tab::Trainer);
            assert_eq!(vm.query().game, "hades");
            assert_eq!(vm.visible().as_slice(), &[1]);
        });
    assert_eq!(Tab::ALL.map(Tab::label), ["Trainer", "Proton"]);
}

#[test]
fn a_resync_refetches_and_coalesces_while_a_read_is_in_flight() {
    let _ = loaded()
        .step(Intent::Resync, [Effect::FetchReports])
        .step(Intent::Resync, [])
        .step(Intent::Load, [])
        .step(Intent::Loaded(Ok(Vec::new())), [Effect::FetchReports])
        .assert_state(|vm| {
            assert!(vm.loading(), "still waiting for the newer read");
            assert_eq!(vm.reports().len(), 3, "the outdated result was dropped");
        })
        .step(Intent::Loaded(Ok(reports())), [])
        .assert_state(|vm| assert!(!vm.loading()))
        .step(Intent::Loaded(Ok(Vec::new())), [])
        .assert_state(|vm| assert_eq!(vm.reports().len(), 3, "an unsolicited result is ignored"));
}

#[test]
fn a_failed_read_keeps_the_reports_and_a_retry_clears_the_error() {
    let _ = loaded()
        .step(Intent::Resync, [Effect::FetchReports])
        .step(Intent::Loaded(Err(failure())), [])
        .assert_state(|vm| {
            assert_eq!(vm.results(), Results::Failed("community index unreadable"));
            assert_eq!(vm.reports().len(), 3);
        })
        .step(Intent::Resync, [Effect::FetchReports])
        .assert_state(|vm| assert_eq!(vm.results(), Results::Loading));
}
