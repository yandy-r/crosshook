//! View mode, selection, load state, favorites availability and notices.

use super::{
    LibraryEffect as Effect, LibraryFilter, LibraryIntent as Intent, LibraryNotice,
    LibraryViewMode, LibraryViewModel, LoadState, ProfileCard, NOTICE_HISTORY,
};
use crate::testing::fixtures::card;
use crate::testing::Script;
use crate::{ServiceError, ServiceErrorKind};

fn io_error() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Io, "settings could not be written")
}

fn cards(names: &[&str]) -> Vec<ProfileCard> {
    names.iter().map(|name| card(name).build()).collect()
}

fn loaded(names: &[&str]) -> Script<LibraryViewModel> {
    Script::new(LibraryViewModel::default()).step(Intent::ProfilesLoaded(Ok(cards(names))), [])
}

#[test]
fn view_mode_defaults_to_grid_and_takes_the_stored_value() {
    Script::new(LibraryViewModel::default())
        .assert_state(|vm| assert_eq!(vm.view_mode(), LibraryViewMode::Grid))
        .step(Intent::LoadViewMode, [Effect::LoadViewMode])
        .step(Intent::ViewModeLoaded(Ok(LibraryViewMode::List)), [])
        .assert_state(|vm| assert_eq!(vm.view_mode(), LibraryViewMode::List))
        .into_inner();
}

#[test]
fn a_failed_read_keeps_grid() {
    Script::new(LibraryViewModel::default())
        .step(Intent::ViewModeLoaded(Err(io_error())), [])
        .assert_state(|vm| {
            assert_eq!(vm.view_mode(), LibraryViewMode::Grid);
            assert_eq!(vm.notices_after(0).count(), 0, "a read failure is silent");
        })
        .into_inner();
}

#[test]
fn picking_a_mode_applies_at_once_and_saves_only_changes() {
    Script::new(LibraryViewModel::default())
        .step(Intent::ViewModeLoaded(Ok(LibraryViewMode::Grid)), [])
        .step(
            Intent::SetViewMode(LibraryViewMode::List),
            [Effect::SaveViewMode(LibraryViewMode::List)],
        )
        .assert_state(|vm| assert_eq!(vm.view_mode(), LibraryViewMode::List))
        .step(Intent::SetViewMode(LibraryViewMode::List), [])
        .step(
            Intent::SetViewMode(LibraryViewMode::Grid),
            [Effect::SaveViewMode(LibraryViewMode::Grid)],
        )
        .into_inner();
}

#[test]
fn a_pick_matching_the_default_is_saved_before_the_stored_value_loads() {
    Script::new(LibraryViewModel::default())
        .step(
            Intent::SetViewMode(LibraryViewMode::Grid),
            [Effect::SaveViewMode(LibraryViewMode::Grid)],
        )
        .step(Intent::ViewModeLoaded(Ok(LibraryViewMode::List)), [])
        .assert_state(|vm| assert_eq!(vm.view_mode(), LibraryViewMode::Grid))
        .into_inner();
}

#[test]
fn a_late_stored_value_never_overrides_the_users_pick() {
    Script::new(LibraryViewModel::default())
        .step(
            Intent::SetViewMode(LibraryViewMode::List),
            [Effect::SaveViewMode(LibraryViewMode::List)],
        )
        .step(Intent::ViewModeLoaded(Ok(LibraryViewMode::Grid)), [])
        .assert_state(|vm| assert_eq!(vm.view_mode(), LibraryViewMode::List))
        .into_inner();
}

#[test]
fn a_failed_save_keeps_the_mode_and_adds_a_notice() {
    Script::new(LibraryViewModel::default())
        .step(
            Intent::SetViewMode(LibraryViewMode::List),
            [Effect::SaveViewMode(LibraryViewMode::List)],
        )
        .step(
            Intent::ViewModeSaved {
                mode: LibraryViewMode::List,
                result: Err(io_error()),
            },
            [],
        )
        .assert_state(|vm| {
            assert_eq!(vm.view_mode(), LibraryViewMode::List);
            assert_eq!(
                vm.notices_after(0).collect::<Vec<_>>(),
                [(1, &LibraryNotice::ViewModeNotSaved(io_error()))]
            );
            assert_eq!(vm.notices_after(1).count(), 0);
        })
        .into_inner();
}

#[test]
fn notices_keep_a_bounded_history_with_increasing_numbers() {
    let mut script = Script::new(LibraryViewModel::default());
    for _ in 0..NOTICE_HISTORY + 3 {
        script = script.step(
            Intent::ViewModeSaved {
                mode: LibraryViewMode::Grid,
                result: Err(io_error()),
            },
            [],
        );
    }
    script
        .assert_state(|vm| {
            let seqs: Vec<u64> = vm.notices_after(0).map(|(seq, _)| seq).collect();
            assert_eq!(seqs.len(), NOTICE_HISTORY);
            assert_eq!(seqs.first(), Some(&4));
            assert_eq!(seqs.last(), Some(&(NOTICE_HISTORY as u64 + 3)));
        })
        .into_inner();
}

#[test]
fn load_state_moves_from_loading_to_failed_or_loaded() {
    Script::new(LibraryViewModel::default())
        .assert_state(|vm| assert_eq!(vm.load_state(), LoadState::Loading))
        .step(Intent::ProfilesLoaded(Err(io_error())), [])
        .assert_state(|vm| assert_eq!(vm.load_state(), LoadState::Failed))
        .step(Intent::Refresh, [Effect::LoadProfiles])
        .step(Intent::ProfilesLoaded(Ok(Vec::new())), [])
        .assert_state(|vm| {
            assert_eq!(vm.load_state(), LoadState::Loaded);
            assert!(vm.has_no_profiles());
        })
        // A later failure keeps the loaded list (banner only).
        .step(Intent::ProfilesLoaded(Err(io_error())), [])
        .assert_state(|vm| assert_eq!(vm.load_state(), LoadState::Loaded))
        .into_inner();
}

#[test]
fn no_matches_is_not_an_empty_library() {
    loaded(&["alpha"])
        .step(Intent::SetQuery("zzz".into()), [])
        .assert_state(|vm| {
            assert_eq!(vm.visible_len(), 0);
            assert!(!vm.has_no_profiles());
        })
        .into_inner();
}

#[test]
fn selection_is_kept_by_name_across_filters_and_reloads() {
    loaded(&["alpha", "beta"])
        .step(
            Intent::Select(Some("beta".into())),
            [Effect::RecordLastUsedProfile("beta".into())],
        )
        .assert_state(|vm| {
            assert_eq!(vm.selected().map(|c| c.name.as_str()), Some("beta"));
            assert_eq!(vm.selected_index(), Some(1));
        })
        .step(Intent::SetQuery("alpha".into()), [])
        .assert_state(|vm| {
            assert_eq!(vm.selected_index(), None, "filtered out");
            assert!(vm.selected().is_some(), "still selected");
        })
        .step(Intent::SetQuery(String::new()), [])
        .step(Intent::ProfilesLoaded(Ok(cards(&["beta"]))), [])
        .assert_state(|vm| assert_eq!(vm.selected_index(), Some(0)))
        .step(Intent::ProfilesLoaded(Ok(cards(&["alpha"]))), [])
        .assert_state(|vm| assert!(vm.selected().is_none(), "deleted profile"))
        .step(Intent::Select(None), [])
        .into_inner();
}

#[test]
fn visible_at_follows_display_order() {
    loaded(&["beta", "alpha"])
        .step(Intent::SetSort(super::LibrarySort::Name), [])
        .assert_state(|vm| {
            assert_eq!(vm.visible_at(0).map(|c| c.name.as_str()), Some("alpha"));
            assert_eq!(vm.visible_at(1).map(|c| c.name.as_str()), Some("beta"));
            assert_eq!(vm.visible_at(2), None);
        })
        .into_inner();
}

#[test]
fn without_a_metadata_store_favorites_are_read_only() {
    let favorite = card("alpha").favorite().build();
    Script::new(LibraryViewModel::default())
        .step(Intent::ProfilesLoaded(Ok(vec![favorite])), [])
        .step(Intent::SetFilter(LibraryFilter::Favorites), [])
        .step(Intent::SetFavoritesAvailable(false), [])
        .assert_state(|vm| {
            assert!(!vm.favorites_available());
            assert_eq!(vm.filter(), LibraryFilter::All, "falls back to All");
        })
        .step(Intent::SetFilter(LibraryFilter::Favorites), [])
        .assert_state(|vm| assert_eq!(vm.filter(), LibraryFilter::All))
        .step(Intent::ToggleFavorite("alpha".into()), [])
        .assert_state(|vm| assert!(vm.visible_at(0).is_some_and(|c| c.is_favorite)))
        .step(Intent::SetFavoritesAvailable(true), [])
        .step(
            Intent::ToggleFavorite("alpha".into()),
            [Effect::SetFavorite {
                name: "alpha".into(),
                favorite: false,
            }],
        )
        .into_inner();
}

#[test]
fn favorites_filter_intersects_with_currently_playing_through_search() {
    // Favorites and Currently Playing are separate chips (one filter at a
    // time, as in Classic); search narrows whichever is active.
    let cards = vec![
        card("alpha").favorite().build(),
        card("beta").build(),
        card("gamma").favorite().build(),
    ];
    Script::new(LibraryViewModel::default())
        .step(Intent::ProfilesLoaded(Ok(cards)), [])
        .step(Intent::SetFilter(LibraryFilter::Favorites), [])
        .step(Intent::SetQuery("GAM".into()), [])
        .assert_state(|vm| assert_eq!(vm.visible_names().collect::<Vec<_>>(), ["gamma"]))
        .into_inner();
}

#[test]
fn a_favorites_refresh_updates_flags_without_a_full_reload() {
    loaded(&["alpha", "beta"])
        .step(Intent::RefreshFavorites, [Effect::LoadFavorites])
        .step(Intent::FavoritesLoaded(Ok(vec!["beta".into()])), [])
        .assert_state(|vm| {
            let flags: Vec<bool> = vm.visible().map(|c| c.is_favorite).collect();
            assert_eq!(flags, [false, true]);
        })
        .step(Intent::FavoritesLoaded(Err(io_error())), [])
        .assert_state(|vm| assert!(vm.visible_at(1).is_some_and(|c| c.is_favorite)))
        .into_inner();
}

#[test]
fn a_favorites_refresh_during_a_save_keeps_the_pending_value_and_confirms_the_stored_one() {
    let set = |favorite| Effect::SetFavorite {
        name: "alpha".into(),
        favorite,
    };
    loaded(&["alpha"])
        .step(Intent::ToggleFavorite("alpha".into()), [set(true)])
        // The stored list predates the save.
        .step(Intent::FavoritesLoaded(Ok(Vec::new())), [])
        .assert_state(|vm| assert!(vm.visible_at(0).is_some_and(|c| c.is_favorite)))
        .step(
            Intent::FavoriteSaved {
                name: "alpha".into(),
                favorite: true,
                result: Err(io_error()),
            },
            [],
        )
        .assert_state(|vm| assert!(vm.visible_at(0).is_some_and(|c| !c.is_favorite)))
        .into_inner();
}
