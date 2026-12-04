//! The Discover page (M4-02, YAN-908): trainer catalog search, facets,
//! external search and external sources.
//!
//! Parity oracle: Classic `DiscoverPage.tsx`, `TrainerDiscoveryPanel.tsx`
//! and `components/discovery/*`. State lives in
//! [`DiscoveryViewModel`]; this module draws it and turns input into
//! intents. Service calls run only through the bridge's
//! `DiscoveryEffects`. Untrusted catalog/external text goes through
//! `crosshook_widgets::text::sanitize`; external links go through the
//! allow-listed [`ExternalLinks`] seam (a refusal shows a toast).

mod cards;
pub(crate) mod controls;
mod external;
mod facets;
pub mod modal;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_a11y;

use std::rc::Rc;

use crosshook_view_model::discovery::{DiscoveryIntent, DiscoveryViewModel};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{SelectState, TextInputState};
use crosshook_widgets::overlay::{ConfirmSpec, Overlays, ToastSpec};
use crosshook_widgets::r#virtual::{Layout, VirtualListState};
use crosshook_widgets::theme::styles::{ButtonVariant, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, ScrollHandle, StatefulInteractiveElement as _,
    Styled as _, Window,
};

use crate::bridge::{self, EffectRunner};
use crate::platform::links::ExternalLinks;

use controls::{banner, button, muted, section};

/// Prefix of every focus id on the page.
pub const FOCUS_PREFIX: &str = "discover.";
/// Focus id of the search input: the route's default focus.
pub const SEARCH_ID: &str = "discover.search";
/// Height of a result row.
pub const ROW_HEIGHT: f32 = 76.0;
/// Height of the virtual result list's viewport.
pub const LIST_HEIGHT: f32 = 456.0;

/// What the page needs from outside the view.
#[derive(Clone)]
pub struct DiscoverHost {
    /// Runs the view-model's effects.
    pub runner: Rc<dyn EffectRunner<DiscoveryViewModel>>,
    /// The allow-listed link opener.
    pub links: Rc<dyn ExternalLinks>,
}

/// The page's state.
pub struct DiscoverScreen {
    vm: DiscoveryViewModel,
    runner: Rc<dyn EffectRunner<DiscoveryViewModel>>,
    /// The allow-listed link opener (result cards).
    pub links: Rc<dyn ExternalLinks>,
    overlays: Overlays,
    list: VirtualListState,
    scroll: ScrollHandle,
    search_input: Entity<TextInputState>,
    source_name_input: Entity<TextInputState>,
    source_url_input: Entity<TextInputState>,
    /// The add-source form's current text (runtime-only).
    pub source_name: String,
    /// The add-source form's current URL text (runtime-only).
    pub source_url: String,
    selects: [Entity<SelectState>; 4],
    notices_seen: u64,
    /// Set when a row selection should be handed to a modal caller (the
    /// Trainer tab wires this through the shell; the page records it too).
    pub on_selected: Option<Rc<dyn Fn(crosshook_view_model::discovery::SelectedTrainer, &mut App)>>,
    /// The last trainer chosen in the modal (runtime-only).
    pub last_selection: Option<crosshook_view_model::discovery::SelectedTrainer>,
    trainer_modal: Option<crosshook_widgets::overlay::ModalId>,
    trainer_modal_entity: Option<Entity<modal::TrainerDiscovery>>,
    _subscriptions: Vec<gpui::Subscription>,
}

impl DiscoverScreen {
    /// Builds the screen and loads settings (then the catalog, when enabled).
    pub fn new(
        host: DiscoverHost,
        overlays: Overlays,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = Theme::global(cx).clone();
        let search_input = cx.new(|cx| TextInputState::new(window, cx));
        let source_name_input = cx.new(|cx| TextInputState::new(window, cx));
        let source_url_input = cx.new(|cx| TextInputState::new(window, cx));
        let selects = [
            cx.new(|_| SelectState::new()),
            cx.new(|_| SelectState::new()),
            cx.new(|_| SelectState::new()),
            cx.new(|_| SelectState::new()),
        ];
        let subscriptions = vec![cx.observe_self(Self::flush_notices)];
        let mut screen = Self {
            vm: DiscoveryViewModel::default(),
            runner: host.runner,
            links: host.links,
            overlays,
            list: VirtualListState::new(
                Layout::Rows {
                    height: theme.scaled(ROW_HEIGHT),
                },
                0,
            ),
            scroll: ScrollHandle::new(),
            search_input,
            source_name_input,
            source_url_input,
            source_name: String::new(),
            source_url: String::new(),
            selects,
            notices_seen: 0,
            on_selected: None,
            last_selection: None,
            trainer_modal: None,
            trainer_modal_entity: None,
            _subscriptions: subscriptions,
        };
        screen.send(DiscoveryIntent::Mount, cx);
        screen
    }

    /// Reduces `intent` and runs its effects.
    pub fn send(&mut self, intent: DiscoveryIntent, cx: &mut Context<Self>) {
        let runner = self.runner.clone();
        bridge::dispatch(self, intent, |screen| &mut screen.vm, &runner, cx);
    }

    /// The view-model, for tests.
    pub fn view_model(&self) -> &DiscoveryViewModel {
        &self.vm
    }

    /// The link seam and overlays (result cards open sources through them).
    pub fn links_and_overlays(&self) -> (Rc<dyn ExternalLinks>, Overlays) {
        (self.links.clone(), self.overlays.clone())
    }

    /// The page's scroller, for focus reveal.
    pub fn scroll_handle(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// Shows each fresh notice once as a toast.
    fn flush_notices(&mut self, cx: &mut Context<Self>) {
        let Some(notice) = self.vm.notice().cloned() else {
            return;
        };
        if notice.seq <= self.notices_seen {
            return;
        }
        self.notices_seen = notice.seq;
        let spec = if notice.error {
            ToastSpec::error(notice.text.clone())
        } else {
            ToastSpec::info(notice.text.clone())
        };
        self.overlays.toast(spec, cx);
    }

    /// Opens the TrainerDiscovery modal; the chosen trainer is recorded and
    /// toasted, and forwarded to `on_selected` when a caller wired one.
    pub fn open_trainer_modal(&mut self, cx: &mut Context<Self>) {
        let host = DiscoverHost {
            runner: self.runner.clone(),
            links: self.links.clone(),
        };
        let me = cx.entity().downgrade();
        let on_selected: modal::OnSelected = Rc::new(move |selected, cx| {
            me.update(cx, |screen, cx| {
                screen.last_selection = Some(selected.clone());
                if let Some(callback) = screen.on_selected.clone() {
                    callback(selected.clone(), cx);
                }
                screen.overlays.toast(
                    ToastSpec::info(format!("Selected trainer for {}", selected.game_name)),
                    cx,
                );
            })
            .ok();
        });
        match modal::open_trainer_discovery(&self.overlays.clone(), host, on_selected, cx) {
            Some((id, entity)) => {
                // The modal's async loads notify only its own entity; forward
                // those notifications so the shell redraws the overlay.
                cx.observe(&entity, |_, _, cx| cx.notify()).detach();
                self.trainer_modal = Some(id);
                self.trainer_modal_entity = Some(entity);
            }
            None => {
                self.overlays
                    .toast(ToastSpec::error("Could not open Trainer Discovery."), cx);
            }
        }
    }

    /// The open TrainerDiscovery modal, if any (tests).
    pub fn trainer_modal(&self) -> Option<crosshook_widgets::overlay::ModalId> {
        self.trainer_modal
    }

    /// How many overlays are open (tests).
    pub fn overlay_depth(&self, cx: &App) -> usize {
        self.overlays.depth(cx)
    }

    /// Opens the consent confirm; only an explicit accept enables discovery.
    fn ask_consent(&mut self, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        let spec = ConfirmSpec::new(
            "Enable Trainer Discovery?",
            "Trainer Discovery links to external community sources. CrossHook does not host, distribute, or endorse any trainers or third-party content. You are responsible for complying with applicable laws and each game's terms of service; using trainers online may result in account bans.",
        )
        .confirm_label("I Understand");
        let opened = self
            .overlays
            .confirm_then(spec, cx, move |confirmed, _, cx| {
                if confirmed {
                    me.update(cx, |screen, cx| {
                        screen.send(DiscoveryIntent::EnableDiscovery, cx);
                    })
                    .ok();
                }
            });
        if opened.is_none() {
            self.overlays.toast(
                ToastSpec::error("Could not open the confirmation dialog."),
                cx,
            );
        }
    }
}

/// Builds the page and registers its controls with `focus`, in Tab order.
pub fn build(
    screen: &Entity<DiscoverScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let scroll = screen.read(cx).scroll.clone();
    let (enabled, seen, loading) = {
        let vm = &screen.read(cx).vm;
        (vm.discovery_enabled(), vm.settings_seen(), vm.loading())
    };
    let mut body = div().flex().flex_col().gap(theme.spacing(20.0));
    if !seen || !enabled {
        body = body.child(gate(screen, &theme, focus, window, cx));
    } else {
        let target = screen.clone();
        let find = button(
            &theme,
            "discover.find-trainer",
            "Find a trainer…",
            ButtonVariant::Primary,
            false,
        )
        .on_activate(move |_, cx| {
            target.update(cx, DiscoverScreen::open_trainer_modal);
        })
        .build(focus, window, cx);
        body = body.child(find);
        body = body.child(cards::catalog_section(screen, &theme, focus, window, cx));
        body = body.child(external::external_section(
            screen, &theme, focus, window, cx,
        ));
        body = body.child(external::sources_section(screen, &theme, focus, window, cx));
    }
    let _ = loading;
    div()
        .id("discover.scroll")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .child(div().flex().flex_col().gap(theme.spacing(20.0)).child(body))
        .into_any_element()
}

/// The disabled gate (Classic's consent gate): explainer plus Enable.
fn gate(
    screen: &Entity<DiscoverScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let target = screen.clone();
    let enable = button(
        theme,
        "discover.enable",
        "Enable Trainer Discovery",
        ButtonVariant::Primary,
        false,
    )
    .on_activate(move |_, cx| {
        target.update(cx, DiscoverScreen::ask_consent);
    })
    .build(focus, window, cx);
    let body = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .child(muted(
            theme,
            "Trainer Discovery is disabled. Enable it to search community trainer sources.",
        ))
        .child(enable)
        .into_any_element();
    section(theme, "Trainer Discovery", None, Vec::new(), body)
}

/// The degraded banner (shared text with Classic `DiscoveryDegradedBanner`).
pub fn degraded_banner(theme: &Theme) -> AnyElement {
    banner(
        theme,
        Tone::Warning,
        crosshook_view_model::discovery::DEGRADED_MESSAGE,
        Vec::new(),
    )
}
