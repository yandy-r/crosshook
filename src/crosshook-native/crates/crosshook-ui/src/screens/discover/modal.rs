//! The TrainerDiscovery modal (M4-02, YAN-908): a ModalStack dialog with a
//! focus trap and an overlay focus zone (the overlay host owns both), Escape
//! / gamepad-B close via the modal's dismiss policy, and a typed
//! [`SelectedTrainer`] handed back to the caller on selection.
//!
//! Launched from the Discover page ("Find a trainer") and from the Hero
//! Trainer tab. The modal owns a fresh [`DiscoveryViewModel`] driven
//! through the same bridge runner as the page, so no discovery call runs on
//! the UI thread and the offline/degraded behavior is the service's.

use std::rc::Rc;

use crosshook_view_model::discovery::{
    band_label, compatibility_band, DiscoveryIntent, DiscoveryViewModel, SelectedTrainer,
};
use crosshook_widgets::focus::{A11y, Role};
use crosshook_widgets::overlay::{ModalId, ModalSpec, Overlays};
use crosshook_widgets::text::sanitize;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Styled as _,
};

use crate::bridge::{self, EffectRunner};

use super::DiscoverHost;

/// The caller of the modal: receives the selected trainer, typed.
pub type OnSelected = Rc<dyn Fn(SelectedTrainer, &mut App)>;

/// The modal's state: its own view-model, fed by the Discover runner.
pub struct TrainerDiscovery {
    vm: DiscoveryViewModel,
    runner: Rc<dyn EffectRunner<DiscoveryViewModel>>,
}

impl TrainerDiscovery {
    /// Builds the modal state and loads settings/catalog.
    pub fn new(host: DiscoverHost, cx: &mut Context<Self>) -> Self {
        let mut modal = Self {
            vm: DiscoveryViewModel::default(),
            runner: host.runner,
        };
        modal.send(DiscoveryIntent::Mount, cx);
        modal
    }

    /// Reduces `intent` and runs its effects.
    pub fn send(&mut self, intent: DiscoveryIntent, cx: &mut Context<Self>) {
        let runner = self.runner.clone();
        bridge::dispatch(self, intent, |modal| &mut modal.vm, &runner, cx);
    }

    /// The view-model, for tests.
    pub fn view_model(&self) -> &DiscoveryViewModel {
        &self.vm
    }
}

/// Opens the TrainerDiscovery modal over `overlays`. Returns `None` when the
/// overlay stack is full (nothing opened, nothing selected). Selecting a row
/// closes the modal first, then calls `on_selected` with the typed trainer.
pub fn open_trainer_discovery(
    overlays: &Overlays,
    host: DiscoverHost,
    on_selected: OnSelected,
    cx: &mut App,
) -> Option<(ModalId, Entity<TrainerDiscovery>)> {
    let modal = cx.new(|cx| TrainerDiscovery::new(host, cx));
    let weak_overlays = overlays.downgrade();
    let content_modal = modal.clone();
    let spec = ModalSpec::new("Trainer Discovery")
        .description("Search community trainer sources. CrossHook does not host, distribute, or endorse any trainers.")
        .initial_focus("close");
    let id = overlays.open_modal(
        spec,
        move |modal_cx, focus, window, cx| {
            let theme = Theme::global(cx).clone();
            let entries: Vec<(String, String, &'static str)> = content_modal
                .read(cx)
                .vm
                .entries()
                .iter()
                .map(|entry| {
                    (
                        entry.key(),
                        sanitize(entry.game_label(), 120, "Untitled profile"),
                        band_label(compatibility_band(entry.compatibility_rating.as_deref())),
                    )
                })
                .collect();
            let loading = content_modal.read(cx).vm.loading();
            let mut body = div().flex().flex_col().gap(theme.spacing(8.0));
            if entries.is_empty() {
                body = body.child(
                    styles::text(&theme, TextRole::Muted)
                        .apply(div())
                        .child(if loading {
                            "Loading trainer catalog…"
                        } else {
                            "No trainers found. Enable Trainer Discovery and sync community taps, then try again."
                        }),
                );
            }
            for (index, (key, game, band)) in entries.into_iter().enumerate() {
                let label = format!("{game}, {band}");
                let select_modal = content_modal.clone();
                let select_overlays = weak_overlays.clone();
                let select_selected = on_selected.clone();
                let modal_id = modal_cx.id;
                let button = styles::button(&theme, ButtonVariant::Secondary, ButtonSize::Compact)
                    .apply(div().id("button-face"), true)
                    .flex()
                    .items_center()
                    .child(label.clone());
                body = body.child(
                    modal_cx
                        .focusable(
                            &format!("trainer.{index}"),
                            A11y::new(Role::Button, label),
                            button,
                        )
                        .on_activate(move |_, cx| {
                            select_modal.update(cx, |modal, cx| {
                                modal.send(DiscoveryIntent::SelectEntry(key.clone()), cx);
                            });
                            let selected = select_modal.read(cx).vm.selected().cloned();
                            if let Some(overlays) = select_overlays.upgrade() {
                                overlays.close(modal_id, cx);
                            }
                            if let Some(selected) = selected {
                                select_selected(selected, cx);
                            }
                        })
                        .build(focus, window, cx),
                );
            }
            if content_modal.read(cx).vm.can_show_more() {
                let more_modal = content_modal.clone();
                let more = styles::button(
                    &theme,
                    ButtonVariant::Secondary,
                    ButtonSize::Compact,
                )
                .apply(div().id("button-face"), true)
                .flex()
                .items_center()
                .child("Show more");
                body = body.child(
                    modal_cx
                        .focusable(
                            "show-more",
                            A11y::new(Role::Button, "Show more"),
                            more,
                        )
                        .on_activate(move |_, cx| {
                            more_modal.update(cx, |modal, cx| {
                                modal.send(DiscoveryIntent::ShowMore, cx);
                            });
                        })
                        .build(focus, window, cx),
                );
            }
            let close_overlays = weak_overlays.clone();
            let modal_id = modal_cx.id;
            let close = styles::button(&theme, ButtonVariant::Primary, ButtonSize::Compact)
                .apply(div().id("button-face"), true)
                .flex()
                .items_center()
                .child("Close");
            body = body.child(
                modal_cx
                    .focusable("close", A11y::new(Role::Button, "Close"), close)
                    .on_activate(move |_, cx| {
                        if let Some(overlays) = close_overlays.upgrade() {
                            overlays.close(modal_id, cx);
                        }
                    })
                    .build(focus, window, cx),
            );
            body.into_any_element()
        },
        cx,
    )?;
    Some((id, modal))
}
