//! Pure reducer tests: facet toggle, show-more paging, offline/degraded
//! state, source validation. No I/O.

use super::*;
use crate::ServiceError;

fn entry(game: &str, tap: &str, path: &str) -> CatalogEntry {
    CatalogEntry {
        tap_url: tap.to_owned(),
        relative_path: path.to_owned(),
        manifest_path: path.to_owned(),
        game_name: Some(game.to_owned()),
        game_version: None,
        trainer_name: Some("Trainer".to_owned()),
        trainer_version: None,
        proton_version: None,
        compatibility_rating: Some("working".to_owned()),
        author: None,
        description: None,
        platform_tags: None,
        trainer_loading_mode: Some("source_directory".to_owned()),
        sources: Vec::new(),
    }
}

fn page(entries: Vec<CatalogEntry>, total: i64, degraded: bool) -> CatalogPage {
    CatalogPage {
        entries,
        facets: CatalogFacets::default(),
        total_count: total,
        tap_count: 1,
        degraded,
    }
}

fn enabled_vm() -> DiscoveryViewModel {
    let mut vm = DiscoveryViewModel::default();
    assert_eq!(
        vm.reduce(DiscoveryIntent::Mount),
        vec![DiscoveryEffect::LoadSettings]
    );
    let effects = vm.reduce(DiscoveryIntent::SettingsLoaded {
        discovery_enabled: true,
        offline: false,
        sources: vec![ExternalSource {
            source_id: "fling".to_owned(),
            display_name: "FLiNG".to_owned(),
            base_url: "https://flingtrainer.com/".to_owned(),
            source_type: "wordpress_rss".to_owned(),
            enabled: true,
        }],
    });
    assert!(matches!(
        effects[0],
        DiscoveryEffect::LoadCatalog {
            generation: 1,
            append: false,
            ..
        }
    ));
    vm
}

#[test]
fn facet_toggle_filters_and_clears() {
    let mut vm = enabled_vm();
    let effects = vm.reduce(DiscoveryIntent::SetFacet(
        FacetKey::LoadingMode,
        Some("copy_to_prefix".to_owned()),
    ));
    assert_eq!(
        vm.facet_selection(FacetKey::LoadingMode),
        Some("copy_to_prefix")
    );
    match &effects[0] {
        DiscoveryEffect::LoadCatalog {
            query,
            append: false,
            ..
        } => {
            assert_eq!(query.loading_modes, vec!["copy_to_prefix".to_owned()]);
            assert_eq!(query.offset, Some(0));
        }
        other => panic!("expected catalog reload, got {other:?}"),
    }
    // Picking the same value again is a no-op (a pick replaces, never
    // stacks).
    assert!(vm
        .reduce(DiscoveryIntent::SetFacet(
            FacetKey::LoadingMode,
            Some("copy_to_prefix".to_owned()),
        ))
        .is_empty());
    // The "All" option clears the dimension.
    let effects = vm.reduce(DiscoveryIntent::SetFacet(FacetKey::LoadingMode, None));
    assert_eq!(vm.facet_selection(FacetKey::LoadingMode), None);
    assert_eq!(effects.len(), 1);
    // ClearFilters drops every dimension but keeps the search text.
    vm.reduce(DiscoveryIntent::SetFacet(
        FacetKey::Tap,
        Some("https://x/t.git".to_owned()),
    ));
    vm.reduce(DiscoveryIntent::ClearFilters);
    assert!(!vm.has_active_filters());
}

#[test]
fn show_more_pages_by_loaded_count_and_dedupes() {
    let mut vm = enabled_vm();
    vm.reduce(DiscoveryIntent::CatalogLoaded {
        generation: 1,
        append: false,
        result: Ok(page(vec![entry("A", "https://t", "a.json")], 3, false)),
    });
    assert!(vm.can_show_more());
    let effects = vm.reduce(DiscoveryIntent::ShowMore);
    match &effects[0] {
        DiscoveryEffect::LoadCatalog {
            generation: 2,
            append: true,
            query,
        } => {
            assert_eq!(query.offset, Some(1));
            assert_eq!(query.limit, Some(PAGE_SIZE));
        }
        other => panic!("expected append load, got {other:?}"),
    }
    // A stale generation is ignored.
    vm.reduce(DiscoveryIntent::CatalogLoaded {
        generation: 1,
        append: true,
        result: Ok(page(vec![entry("B", "https://t", "b.json")], 3, false)),
    });
    assert_eq!(vm.entries().len(), 1);
    vm.reduce(DiscoveryIntent::CatalogLoaded {
        generation: 2,
        append: true,
        result: Ok(page(
            vec![
                entry("A", "https://t", "a.json"),
                entry("B", "https://t", "b.json"),
            ],
            3,
            false,
        )),
    });
    assert_eq!(
        vm.entries().len(),
        2,
        "duplicate keys are not appended twice"
    );
}

#[test]
fn offline_external_failure_surfaces_and_degraded_flag_is_kept() {
    let mut vm = enabled_vm();
    vm.reduce(DiscoveryIntent::CatalogLoaded {
        generation: 1,
        append: false,
        result: Ok(page(vec![entry("A", "https://t", "a.json")], 1, true)),
    });
    assert!(vm.degraded());
    assert!(DEGRADED_MESSAGE.contains("reduced mode"));
    vm.reduce(DiscoveryIntent::SearchChanged("A".to_owned()));
    let generation = vm.external_generation;
    vm.reduce(DiscoveryIntent::ExternalLoaded {
        generation,
        result: Err(ServiceError::new(
            crate::ServiceErrorKind::Unavailable,
            "offline mode is enabled",
        )),
    });
    assert_eq!(vm.external_error(), Some("offline mode is enabled"));
    // The cached catalog stays searchable offline.
    assert_eq!(vm.entries().len(), 1);
}

#[test]
fn disabled_discovery_loads_nothing_until_enabled() {
    let mut vm = DiscoveryViewModel::default();
    let effects = vm.reduce(DiscoveryIntent::SettingsLoaded {
        discovery_enabled: false,
        offline: true,
        sources: Vec::new(),
    });
    assert!(effects.is_empty());
    assert_eq!(
        vm.reduce(DiscoveryIntent::EnableDiscovery),
        vec![DiscoveryEffect::SaveDiscoveryEnabled]
    );
    let effects = vm.reduce(DiscoveryIntent::DiscoveryEnabled(Ok(())));
    assert!(vm.discovery_enabled());
    assert!(matches!(effects[0], DiscoveryEffect::LoadCatalog { .. }));
}

#[test]
fn source_add_validates_https_and_duplicates() {
    let mut vm = enabled_vm();
    assert!(vm
        .reduce(DiscoveryIntent::AddSource {
            display_name: "Bad".to_owned(),
            base_url: "http://example.com/".to_owned(),
        })
        .is_empty());
    assert!(vm.notice().is_some_and(|n| n.error));
    let effects = vm.reduce(DiscoveryIntent::AddSource {
        display_name: "My Source".to_owned(),
        base_url: "https://example.com/".to_owned(),
    });
    match &effects[0] {
        DiscoveryEffect::SaveSources(sources) => {
            assert_eq!(sources.len(), 2);
            assert_eq!(sources[1].source_id, "my-source");
        }
        other => panic!("expected SaveSources, got {other:?}"),
    }
    assert_eq!(source_id_for("FLiNG Trainer!"), "fling-trainer");
    assert_eq!(short_tap_label("https://github.com/o/tap.git"), "tap");
}

#[test]
fn select_entry_returns_typed_trainer() {
    let mut vm = enabled_vm();
    vm.reduce(DiscoveryIntent::CatalogLoaded {
        generation: 1,
        append: false,
        result: Ok(page(
            vec![entry("Elden Ring", "https://t", "er.json")],
            1,
            false,
        )),
    });
    vm.reduce(DiscoveryIntent::SelectEntry(
        "https://t::er.json".to_owned(),
    ));
    let selected = vm.selected().expect("selected trainer");
    assert_eq!(selected.game_name, "Elden Ring");
    assert_eq!(selected.manifest_path, "er.json");
    assert_eq!(compatibility_band(Some("gold")), "unknown");
    assert_eq!(
        loading_mode_label(Some("copy_to_prefix")),
        "Copy into prefix"
    );
}
