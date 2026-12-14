use std::path::PathBuf;
use std::rc::Rc;

use crosshook_view_model::community::browse::{Browse, Intent};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::form::{SelectState, TextInputState};
use crosshook_widgets::r#virtual::{Layout, VirtualListState};
use gpui::{px, AppContext as _, Context, Entity, EventEmitter, Window};

use super::tap_panel::TapPanel;
use crate::bridge;
use crate::bridge::community::{CatalogPort, CommunityPort, TapPort};

mod view;

pub use view::build_community;

const ROW_HEIGHT: f32 = 64.;

/// An indexed profile was activated, ready for an authorized import preview.
pub struct ProfileChosen(pub PathBuf);

/// Community tap controls and the virtualized local catalog.
pub struct BrowseScreen {
    taps: Entity<TapPanel>,
    port: Rc<dyn CatalogPort>,
    model: Browse,
    rows: VirtualListState,
    search: Entity<TextInputState>,
    compatibility: Entity<SelectState>,
    loading_mode: Entity<SelectState>,
    game: Entity<SelectState>,
    tap_filter: Entity<SelectState>,
    cached_sync: bool,
}

impl EventEmitter<ProfileChosen> for BrowseScreen {}

impl BrowseScreen {
    /// Build a Browse screen using the application's Community service.
    pub fn new(port: Rc<dyn CommunityPort>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_ports(port.clone(), port, window, cx)
    }

    fn with_ports(
        taps: Rc<dyn TapPort>,
        port: Rc<dyn CatalogPort>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let taps = cx.new(|cx| TapPanel::new(taps, window, cx));
        cx.observe(&taps, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&taps, |screen, panel, _, cx| {
            if let Some(cached) = panel.read(cx).cached_sync() {
                screen.cached_sync = cached;
            }
            screen.send(Intent::Refresh, cx);
        })
        .detach();
        Self {
            taps,
            port,
            model: Browse::default(),
            rows: VirtualListState::new(
                Layout::Rows {
                    height: px(ROW_HEIGHT),
                },
                0,
            ),
            search: cx.new(|cx| TextInputState::new(window, cx)),
            compatibility: cx.new(|_| SelectState::new()),
            loading_mode: cx.new(|_| SelectState::new()),
            game: cx.new(|_| SelectState::new()),
            tap_filter: cx.new(|_| SelectState::new()),
            cached_sync: false,
        }
    }

    /// Refresh settings and results when entering Community Browse.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.taps.update(cx, TapPanel::load);
    }

    fn send(&mut self, intent: Intent, cx: &mut Context<Self>) {
        bridge::stall::time_update("Community Browse", || {
            let resets_list = matches!(intent, Intent::Filter(_) | Intent::Refresh);
            for request in self.model.reduce(intent) {
                let work = self.port.page(&request);
                bridge::call(cx, work, move |screen, result, cx| {
                    screen.send(Intent::Loaded(request, result), cx);
                })
                .detach();
            }
            self.rows.set_count(self.model.rows.len());
            if resets_list {
                self.rows.set_cursor(None);
                self.rows.scroll_to(0);
            }
            cx.notify();
        });
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
