//! Discover page tests (`#[gpui::test]`): fake port behind the bridge's
//! effect runner, driven through the real shell.

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::discovery::{
    CatalogEntry, CatalogFacets, CatalogPage, CatalogQuery, DiscoveryIntent, ExternalResponse,
    ExternalSource,
};
use crosshook_view_model::ServiceError;
use crosshook_widgets::theme::Theme;
use gpui::{px, size, Entity, TestAppContext, VisualTestContext};

use super::DiscoverScreen;
use crate::bridge::{DiscoveryEffects, DiscoveryPort, DiscoverySettings, LocalFuture};
use crate::platform::links::{ExternalLinks, LinkOpenError};
use crate::shell::layout::{LayoutLimits, LayoutPrefs};
use crate::shell::{Route, Shell, ShellHost};

#[derive(Default)]
pub(super) struct Backend {
    catalog_queries: Vec<CatalogQuery>,
    external: Vec<String>,
    saved_sources: Vec<Vec<ExternalSource>>,
    enabled: bool,
    offline: bool,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Backend>>);

fn entry(game: &str, path: &str) -> CatalogEntry {
    CatalogEntry {
        tap_url: "https://example.com/tap.git".to_owned(),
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

impl DiscoveryPort for Fake {
    fn load_settings(&self) -> LocalFuture<Result<DiscoverySettings, ServiceError>> {
        let backend = self.0.borrow();
        Box::pin(ready(Ok(DiscoverySettings {
            discovery_enabled: true,
            offline: backend.offline,
            sources: vec![ExternalSource {
                source_id: "fling".to_owned(),
                display_name: "FLiNG".to_owned(),
                base_url: "https://flingtrainer.com/".to_owned(),
                source_type: "wordpress_rss".to_owned(),
                enabled: true,
            }],
        })))
    }

    fn enable_discovery(&self) -> LocalFuture<Result<(), ServiceError>> {
        self.0.borrow_mut().enabled = true;
        Box::pin(ready(Ok(())))
    }

    fn catalog(&self, query: CatalogQuery) -> LocalFuture<Result<CatalogPage, ServiceError>> {
        self.0.borrow_mut().catalog_queries.push(query.clone());
        Box::pin(async move {
            let offset = query.offset.unwrap_or(0) as usize;
            let all = [entry("Elden Ring", "er.json"), entry("Baldur", "bg.json")];
            let entries: Vec<CatalogEntry> = all.iter().skip(offset).take(1).cloned().collect();
            Ok(CatalogPage {
                entries,
                facets: CatalogFacets::default(),
                total_count: 2,
                tap_count: 1,
                degraded: query.query.as_deref() == Some("degraded"),
            })
        })
    }

    fn search_external(
        &self,
        game_name: String,
        _force: bool,
    ) -> LocalFuture<Result<ExternalResponse, ServiceError>> {
        self.0.borrow_mut().external.push(game_name);
        Box::pin(ready(Ok(ExternalResponse {
            results: Vec::new(),
            cached: false,
            cache_age_secs: None,
            is_stale: false,
            offline: false,
        })))
    }

    fn save_sources(
        &self,
        sources: Vec<ExternalSource>,
    ) -> LocalFuture<Result<Vec<ExternalSource>, ServiceError>> {
        self.0.borrow_mut().saved_sources.push(sources.clone());
        Box::pin(ready(Ok(sources)))
    }
}

struct NoLinks;
impl ExternalLinks for NoLinks {
    fn open(&self, _url: String, _cx: &mut gpui::App) -> LocalFuture<Result<(), LinkOpenError>> {
        Box::pin(ready(Err(LinkOpenError::NotAllowed)))
    }
}

pub(super) fn open(
    cx: &mut TestAppContext,
) -> (Entity<Shell>, &mut VisualTestContext, Rc<RefCell<Backend>>) {
    let backend = Rc::new(RefCell::new(Backend::default()));
    let host = ShellHost {
        prefs: LayoutPrefs {
            sidebar_collapsed: false,
            inspector_width: 320,
            console_drawer_height: 280,
        },
        limits: LayoutLimits {
            inspector_width: (240, 640),
            console_drawer_height: (120, 800),
        },
        persist: Rc::new(|_| {}),
        open_classic: Rc::new(|_, _, _| panic!("Discover is ported")),
        detail: "test".into(),
        library: None,
        hero: None,
        launch: None,
        proton_manager: None,
        community: None,
        health: None,
        compatibility: None,
        discover: Some(super::DiscoverHost {
            runner: Rc::new(DiscoveryEffects::new(Fake(backend.clone()))),
            links: Rc::new(NoLinks),
        }),
        host_tools: None,
        settings: None,
        install: None,
        onboarding: None,
        instance_unguarded: false,
        nags: None,
        controller_mode: false,
        collections: None,
        pad_layout: crosshook_widgets::icons::PadLayout::Xbox,
    };
    cx.update(|cx| {
        gpui_component::init(cx);
        Theme::set_global(Theme::default(), cx);
        crosshook_widgets::focus::bind_keys(cx);
        crosshook_widgets::overlay::bind_keys(cx);
        crosshook_widgets::r#virtual::bind_keys(cx);
        crate::shell::actions::bind_keys(cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| Shell::new(host, window, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    view.update_in(cx, |shell, window, cx| {
        shell.navigate(Route::Discover, window, cx);
    });
    cx.run_until_parked();
    (view, cx, backend)
}

pub(super) fn screen(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Entity<DiscoverScreen> {
    view.read_with(cx, |shell, _| shell.discover().cloned().expect("page"))
}

#[gpui::test]
fn facet_toggle_and_show_more_reach_the_port(cx: &mut TestAppContext) {
    let (view, cx, backend) = open(cx);
    let page = screen(&view, cx);
    assert_eq!(page.read_with(cx, |s, _| s.view_model().entries().len()), 1);
    page.update_in(cx, |s, _, cx| {
        s.send(
            DiscoveryIntent::SetFacet(
                crosshook_view_model::discovery::FacetKey::LoadingMode,
                Some("copy_to_prefix".to_owned()),
            ),
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(
        backend
            .borrow()
            .catalog_queries
            .last()
            .unwrap()
            .loading_modes,
        vec!["copy_to_prefix".to_owned()]
    );
    page.update_in(cx, |s, _, cx| s.send(DiscoveryIntent::ShowMore, cx));
    cx.run_until_parked();
    assert_eq!(page.read_with(cx, |s, _| s.view_model().entries().len()), 2);
    assert_eq!(
        backend.borrow().catalog_queries.last().unwrap().offset,
        Some(1)
    );
}

#[gpui::test]
fn modal_opens_selects_and_closes_by_keyboard(cx: &mut TestAppContext) {
    let (view, cx, _backend) = open(cx);
    let page = screen(&view, cx);
    page.update_in(cx, |s, _, cx| s.open_trainer_modal(cx));
    cx.run_until_parked();
    assert_eq!(page.read_with(cx, super::DiscoverScreen::overlay_depth), 1);
    let modal_id = page
        .read_with(cx, |s, _| s.trainer_modal().expect("modal id"))
        .get();
    // Focus the first trainer row in the overlay zone and activate it.
    let row_id = crosshook_widgets::focus::FocusId::new(format!("overlay.{modal_id}.trainer.0"));
    let focused = view.update_in(cx, |shell, window, cx| {
        shell.focus_control(&row_id, window, cx)
    });
    assert!(focused, "modal row is focusable in the overlay zone");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let selected = page.read_with(cx, |s, _| s.last_selection.clone());
    assert_eq!(
        selected.expect("typed selection").game_name,
        "Elden Ring",
        "the modal returns the selected trainer to the caller"
    );
    assert_eq!(
        page.read_with(cx, super::DiscoverScreen::overlay_depth),
        0,
        "selection closes the modal"
    );
}

#[gpui::test]
fn modal_closes_on_escape_without_a_selection(cx: &mut TestAppContext) {
    let (view, cx, _backend) = open(cx);
    let page = screen(&view, cx);
    page.update_in(cx, |s, _, cx| s.open_trainer_modal(cx));
    cx.run_until_parked();
    assert_eq!(page.read_with(cx, super::DiscoverScreen::overlay_depth), 1);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(page.read_with(cx, super::DiscoverScreen::overlay_depth), 0);
    assert!(page.read_with(cx, |s, _| s.last_selection.is_none()));
}

#[gpui::test]
fn offline_degraded_state_is_visible_in_the_view_model(cx: &mut TestAppContext) {
    let (view, cx, _backend) = open(cx);
    let page = screen(&view, cx);
    page.update_in(cx, |s, _, cx| {
        s.send(DiscoveryIntent::SearchChanged("degraded".to_owned()), cx);
    });
    cx.run_until_parked();
    assert!(page.read_with(cx, |s, _| s.view_model().degraded()));
}
