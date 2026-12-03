//! The page's load, refresh and details flows.

use super::{
    AvailabilityFilter, CategoryFilter, Effect, HostToolsModel, HostToolsSnapshot, Intent,
    ToolDetails,
};
use crate::testing::host_tools::snapshot;
use crate::testing::Script;
use crate::{ServiceError, ServiceErrorKind};

fn failure() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Io, "probe failed")
}

fn stale() -> HostToolsSnapshot {
    HostToolsSnapshot {
        stale: true,
        last_checked: "3 days ago".to_owned(),
        ..snapshot()
    }
}

fn loaded() -> Script<HostToolsModel> {
    Script::new(HostToolsModel::default())
        .step(Intent::Load, [Effect::LoadCached(1)])
        .step(Intent::Loaded(1, Ok(Some(snapshot()))), [])
}

#[test]
fn a_fresh_cached_snapshot_paints_first_without_a_probe() {
    let _ = Script::new(HostToolsModel::default())
        .step(Intent::Load, [Effect::LoadCached(1)])
        .assert_state(|m| {
            assert!(m.initial_loading());
            assert_eq!(m.last_checked(), "Never");
        })
        .step(Intent::Loaded(1, Ok(Some(snapshot()))), [])
        .assert_state(|m| {
            assert!(!m.initial_loading());
            assert!(!m.is_refreshing());
            assert_eq!(m.tools().len(), 8);
            assert_eq!(m.last_checked(), "today");
            assert_eq!(m.refresh_label(), "Refresh checks");
            assert!(m.show_capabilities());
        });
}

#[test]
fn no_snapshot_probes_once_then_rereads_the_persisted_snapshot() {
    let _ = Script::new(HostToolsModel::default())
        .step(Intent::Load, [Effect::LoadCached(1)])
        .step(Intent::Loaded(1, Ok(None)), [Effect::Probe])
        .assert_state(|m| {
            assert!(m.initial_loading());
            assert!(m.filters_disabled());
            assert_eq!(m.refresh_label(), "Refreshing\u{2026}");
        })
        .step(Intent::ProbeRunning(true), [])
        .step(Intent::ProbeAnswered(Ok(())), [Effect::LoadCached(2)])
        .step(Intent::Loaded(2, Ok(Some(snapshot()))), [])
        .assert_state(|m| assert_eq!(m.tools().len(), 8))
        // Navigating back re-reads the cache; no second automatic probe.
        .step(Intent::Load, [Effect::LoadCached(3)])
        .step(Intent::Loaded(3, Ok(None)), []);
}

#[test]
fn a_stale_snapshot_shows_then_probes_once() {
    let _ = Script::new(HostToolsModel::default())
        .step(Intent::Load, [Effect::LoadCached(1)])
        .step(Intent::Loaded(1, Ok(Some(stale()))), [Effect::Probe])
        .assert_state(|m| {
            assert_eq!(m.tools().len(), 8);
            assert!(m.is_refreshing());
            assert!(!m.filters_disabled());
        })
        .step(Intent::ProbeAnswered(Ok(())), [Effect::LoadCached(2)])
        .step(Intent::Loaded(2, Ok(Some(stale()))), []);
}

#[test]
fn a_probe_already_running_is_awaited_not_repeated() {
    let _ = Script::new(HostToolsModel::default())
        .step(Intent::ProbeRunning(true), [])
        .step(Intent::Load, [Effect::LoadCached(1)])
        .step(Intent::Loaded(1, Ok(None)), [])
        .assert_state(|m| assert!(m.initial_loading()))
        .step(Intent::Refresh, [])
        .step(Intent::ProbeAnswered(Ok(())), [Effect::LoadCached(2)]);
}

#[test]
fn nothing_persisted_after_a_probe_falls_back_to_one_live_probe() {
    let _ = Script::new(HostToolsModel::default())
        .step(Intent::Load, [Effect::LoadCached(1)])
        .step(Intent::Loaded(1, Ok(None)), [Effect::Probe])
        .step(Intent::ProbeAnswered(Ok(())), [Effect::LoadCached(2)])
        .step(Intent::Loaded(2, Ok(None)), [Effect::ProbeLive(3)])
        .assert_state(|m| assert!(m.is_refreshing()))
        .step(Intent::Refresh, [])
        .step(Intent::LiveLoaded(3, Ok(snapshot())), [])
        .assert_state(|m| {
            assert_eq!(m.tools().len(), 8);
            assert!(!m.is_refreshing());
        });
}

#[test]
fn refresh_failures_keep_the_snapshot_and_show_the_alert() {
    let _ = loaded()
        .step(Intent::Refresh, [Effect::Probe])
        .step(Intent::Refresh, [])
        .step(Intent::ProbeAnswered(Err(failure())), [])
        .assert_state(|m| {
            assert_eq!(m.tools().len(), 8);
            assert_eq!(m.refresh_error(), Some(&failure()));
            assert_eq!(m.initial_error(), None);
        })
        .step(Intent::Refresh, [Effect::Probe])
        .assert_state(|m| assert_eq!(m.refresh_error(), None));
}

#[test]
fn a_failed_first_load_is_the_initial_error() {
    let _ = Script::new(HostToolsModel::default())
        .step(Intent::Load, [Effect::LoadCached(1)])
        .step(Intent::Loaded(1, Ok(None)), [Effect::Probe])
        .step(Intent::ProbeAnswered(Err(failure())), [])
        .assert_state(|m| {
            assert_eq!(m.initial_error(), Some(&failure()));
            assert!(!m.initial_loading());
            assert!(!m.show_capabilities());
        })
        .step(Intent::Refresh, [Effect::Probe]);
}

#[test]
fn stale_answers_are_dropped() {
    let _ = Script::new(HostToolsModel::default())
        .step(Intent::Load, [Effect::LoadCached(1)])
        .step(Intent::Load, [Effect::LoadCached(2)])
        .step(Intent::Loaded(1, Ok(Some(stale()))), [])
        .assert_state(|m| assert!(m.snapshot().is_none()))
        .step(Intent::Loaded(2, Ok(Some(snapshot()))), [])
        .step(Intent::LiveLoaded(9, Ok(stale())), [])
        .assert_state(|m| assert!(!m.snapshot().unwrap().stale));
}

#[test]
fn details_probe_once_then_toggle_and_clear_on_the_next_probe() {
    let details = ToolDetails {
        version: Some("0.8".to_owned()),
        path: Some("/usr/bin/mangohud".to_owned()),
        copy_path: Some("/usr/bin/mangohud".to_owned()),
    };
    let _ = loaded()
        .step(
            Intent::ToggleDetails("mangohud".to_owned()),
            [Effect::ProbeDetails("mangohud".to_owned())],
        )
        .assert_state(|m| assert!(m.probing_details("mangohud")))
        .step(Intent::ToggleDetails("mangohud".to_owned()), [])
        .step(
            Intent::DetailsLoaded("mangohud".to_owned(), Ok(details.clone())),
            [],
        )
        .assert_state(|m| {
            assert!(m.details_open("mangohud"));
            assert_eq!(m.details("mangohud"), Some(&details));
            assert!(!m.probing_details("mangohud"));
        })
        .step(Intent::ToggleDetails("mangohud".to_owned()), [])
        .assert_state(|m| assert!(!m.details_open("mangohud")))
        // Known details reopen without probing.
        .step(Intent::ToggleDetails("mangohud".to_owned()), [])
        .assert_state(|m| assert!(m.details_open("mangohud")))
        .step(Intent::Refresh, [Effect::Probe])
        .step(Intent::ProbeAnswered(Ok(())), [Effect::LoadCached(2)])
        .assert_state(|m| assert_eq!(m.details("mangohud"), None));
}

#[test]
fn a_failed_details_probe_keeps_the_panel_closed_and_alerts() {
    let _ = loaded()
        .step(
            Intent::ToggleDetails("gamemode".to_owned()),
            [Effect::ProbeDetails("gamemode".to_owned())],
        )
        .step(
            Intent::DetailsLoaded("gamemode".to_owned(), Err(failure())),
            [],
        )
        .assert_state(|m| {
            assert!(!m.details_open("gamemode"));
            assert_eq!(m.refresh_error(), Some(&failure()));
        })
        // An answer nobody asked for is ignored.
        .step(
            Intent::DetailsLoaded("gamemode".to_owned(), Ok(ToolDetails::default())),
            [],
        )
        .assert_state(|m| assert_eq!(m.details("gamemode"), None));
}

#[test]
fn filters_and_guidance_are_page_local_state() {
    let _ = loaded()
        .step(Intent::SetCategory(CategoryFilter::Performance), [])
        .step(Intent::SetAvailability(AvailabilityFilter::Available), [])
        .assert_state(|m| {
            let ids: Vec<&str> = m.filtered().iter().map(|t| t.tool_id.as_str()).collect();
            assert_eq!(ids, ["gamescope", "gamemode"]);
            assert_eq!(m.groups().optional.len(), 2);
        })
        .step(Intent::SetQuery("x".repeat(300)), [])
        .assert_state(|m| assert_eq!(m.filters().query.chars().count(), 200))
        .step(Intent::ClearFilters, [])
        .assert_state(|m| {
            assert!(!m.filters().is_active());
            assert_eq!(m.metrics().total, 8);
        })
        .step(Intent::ToggleGuidance("mangohud".to_owned()), [])
        .assert_state(|m| assert!(m.guidance_open("mangohud")))
        .step(Intent::ToggleGuidance("mangohud".to_owned()), [])
        .assert_state(|m| assert!(!m.guidance_open("mangohud")));
}

#[test]
fn a_new_read_clears_the_last_error() {
    let _ = loaded()
        .step(Intent::Refresh, [Effect::Probe])
        .step(Intent::ProbeAnswered(Err(failure())), [])
        // Another surface's probe succeeds: the re-read clears the alert.
        .step(Intent::ProbeAnswered(Ok(())), [Effect::LoadCached(2)])
        .assert_state(|m| assert_eq!(m.refresh_error(), None))
        .step(Intent::Loaded(2, Ok(Some(snapshot()))), [])
        .assert_state(|m| assert_eq!(m.error(), None));
}

#[test]
fn a_live_probe_survives_a_navigation_reread() {
    let _ = Script::new(HostToolsModel::default())
        .step(Intent::Load, [Effect::LoadCached(1)])
        .step(Intent::Loaded(1, Ok(None)), [Effect::Probe])
        .step(Intent::ProbeAnswered(Ok(())), [Effect::LoadCached(2)])
        .step(Intent::Loaded(2, Ok(None)), [Effect::ProbeLive(3)])
        .step(Intent::Load, [Effect::LoadCached(4)])
        .step(Intent::Loaded(4, Ok(None)), [])
        .step(Intent::LiveLoaded(3, Ok(snapshot())), [])
        .assert_state(|m| {
            assert!(!m.is_refreshing());
            assert_eq!(m.tools().len(), 8);
        });
}

#[test]
fn each_visit_rechecks_a_stale_snapshot() {
    let _ = Script::new(HostToolsModel::default())
        .step(Intent::Load, [Effect::LoadCached(1)])
        .step(Intent::Loaded(1, Ok(Some(stale()))), [Effect::Probe])
        .step(Intent::ProbeAnswered(Ok(())), [Effect::LoadCached(2)])
        .step(Intent::Loaded(2, Ok(Some(stale()))), [])
        .step(Intent::Load, [Effect::LoadCached(3)])
        .step(Intent::Loaded(3, Ok(Some(stale()))), [Effect::Probe]);
}
