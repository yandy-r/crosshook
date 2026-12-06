//! The migration review modal (Classic `MigrationReviewModal.tsx`, `MigrationTable.tsx`): the
//! scan's rows (safe ones pre-selected, the rest under "Needs manual review" with their
//! warnings), per-row Apply, Apply selected as one batch, and the profiles nothing can replace.
//!
//! The modal has its own focus scope (the overlay layer); Escape and B close it. It is opened
//! and closed by the view-model's review state, so it never touches route history.

use std::rc::Rc;

use crosshook_view_model::proton_manager::migration::{MigrationIntent, ReviewPhase};
use crosshook_view_model::proton_manager::ProtonManagerIntent;
use crosshook_widgets::collapsible::CollapsibleSection;
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::overlay::{DismissPolicy, ModalCx, ModalSpec};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Context, InteractiveElement as _,
    IntoElement as _, ParentElement as _, ScrollHandle, StatefulInteractiveElement as _,
    Styled as _, Toggled, WeakEntity, Window,
};

use super::controls::banner;
use super::{migration_rows, ProtonManagerScreen};

/// The dialog's title.
pub const TITLE: &str = "Fix Proton Paths";
/// Focus suffixes inside the modal.
pub const SELECT_ALL: &str = "select-all";
pub const APPLY_SELECTED: &str = "apply-selected";
pub const RESCAN: &str = "rescan";
pub const CLOSE: &str = "close";
pub const MANUAL_REVIEW: &str = "manual-review";

/// Focus suffix of a row's checkbox or Apply button.
pub fn row_suffix(index: usize, control: &str) -> String {
    format!("row.{index}.{control}")
}

impl ProtonManagerScreen {
    /// Opens the modal when the review opened, and drops the handle once it closed.
    pub(super) fn sync_migration_modal(&mut self, cx: &mut Context<Self>) {
        let open = self.vm.migration().is_open();
        match (open, self.migration_modal) {
            (true, None) => {
                self.manual_review.reset();
                let me = cx.entity().downgrade();
                let scroll = self.migration_scroll.clone();
                let on_close = me.clone();
                let spec = ModalSpec::new(TITLE)
                    .dismiss(DismissPolicy::DIALOG)
                    .width(820.0)
                    .initial_focus(CLOSE)
                    .on_dismiss(move |_, _, _, cx| {
                        on_close
                            .update(cx, |screen, cx| {
                                screen.migration_modal = None;
                                let close = ProtonManagerIntent::Migration(MigrationIntent::Close);
                                screen.send(close, cx);
                            })
                            .ok();
                    });
                let opened = self.overlays.open_modal(
                    spec,
                    move |mcx, focus, window, cx| content(&me, &scroll, mcx, focus, window, cx),
                    cx,
                );
                match opened {
                    Some(id) => self.migration_modal = Some(id),
                    // A full overlay stack: nothing was shown, so the review is closed again.
                    None => {
                        let me = cx.entity().downgrade();
                        cx.defer(move |cx| {
                            me.update(cx, |screen, cx| {
                                let close = ProtonManagerIntent::Migration(MigrationIntent::Close);
                                screen.send(close, cx);
                            })
                            .ok();
                        });
                    }
                }
            }
            (false, Some(id)) => {
                // Deferred: closing runs the modal's dismiss handler, which updates this screen.
                self.migration_modal = None;
                let overlays = self.overlays.clone();
                cx.defer(move |cx| overlays.close(id, cx));
            }
            _ => {}
        }
    }
}

type SendFn = Rc<dyn Fn(MigrationIntent, &mut App)>;

fn content(
    me: &WeakEntity<ProtonManagerScreen>,
    scroll: &ScrollHandle,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Some(screen) = me.upgrade() else {
        return div().into_any_element();
    };
    let review = screen.read(cx).vm.migration().clone();
    let manual_review = {
        let me = me.clone();
        ManualReview {
            open: screen.update(cx, |s, _| s.manual_review.latched(false)),
            on_toggle: Rc::new(move |open, cx| {
                me.update(cx, |s, cx| {
                    s.manual_review.set(open);
                    cx.notify();
                })
                .ok();
            }),
        }
    };
    let theme = Theme::global(cx).clone();
    let send: SendFn = {
        let me = me.clone();
        Rc::new(move |intent, cx| {
            me.update(cx, |s, cx| {
                s.send(ProtonManagerIntent::Migration(intent), cx);
            })
            .ok();
        })
    };
    let prefix = mcx.focus_id("").as_str().to_owned();
    focus.track_scroll_on_layer(scroll, mcx.layer, move |id| {
        id.as_str().starts_with(&prefix)
    });
    let mut ui = Ui {
        theme: &theme,
        mcx,
        focus,
        window,
        send: &send,
    };
    let body = match review.phase() {
        ReviewPhase::Closed | ReviewPhase::Scanning => {
            migration_rows::muted(&theme, "Scanning profiles…")
        }
        ReviewPhase::Failed(text) => banner(
            &theme,
            "proton-manager.migration.failed",
            Tone::Danger,
            text.clone(),
            Vec::new(),
            cx,
        ),
        ReviewPhase::Review(scan) => {
            migration_rows::rows(&mut ui, &review, scan, &manual_review, cx)
        }
    };
    let busy = review.batch_running();
    let count = review.selected_count();
    let apply = ui.button(
        APPLY_SELECTED,
        &if busy {
            format!("Updating {count} profile{}…", plural(count))
        } else {
            format!("Apply selected ({count})")
        },
        ButtonVariant::Primary,
        busy || count == 0 || !matches!(review.phase(), ReviewPhase::Review(_)),
        MigrationIntent::ApplySelected,
        cx,
    );
    let rescan = ui.button(
        RESCAN,
        "Rescan",
        ButtonVariant::Secondary,
        busy || review.phase() == &ReviewPhase::Scanning,
        MigrationIntent::Rescan,
        cx,
    );
    let (overlays, id) = (screen.read(cx).overlays.clone(), mcx.id);
    let close = ui.action(
        CLOSE,
        "Close",
        ButtonVariant::Ghost,
        false,
        move |cx| overlays.close(id, cx),
        cx,
    );
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .child(
            styles::text(&theme, TextRole::Eyebrow)
                .apply(div())
                .child("Migration"),
        )
        .child(
            styles::text(&theme, TextRole::Heading)
                .apply(div())
                .child(TITLE),
        )
        .children(
            review
                .notice()
                .map(|notice| migration_rows::notice_banner(&theme, notice, cx)),
        )
        .child(
            div()
                .id("proton-manager.migration.rows")
                .max_h(theme.scaled(440.0))
                .overflow_y_scroll()
                .track_scroll(scroll)
                .child(body),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(theme.spacing(8.0))
                .child(close)
                .child(rescan)
                .child(apply),
        )
        .into_any_element()
}

/// Whether the "Needs Manual Review" group is open, and the screen's toggle.
pub(super) struct ManualReview {
    pub(super) open: bool,
    pub(super) on_toggle: Rc<dyn Fn(bool, &mut App)>,
}

/// What every control in the modal needs.
pub(super) struct Ui<'a> {
    pub(super) theme: &'a Theme,
    mcx: &'a ModalCx,
    focus: &'a mut FocusLayer,
    window: &'a mut Window,
    send: &'a SendFn,
}

impl Ui<'_> {
    fn focusable(&self, suffix: &str, a11y: A11y, face: impl gpui::IntoElement) -> Focusable {
        Focusable::new(self.mcx.focus_id(suffix), Zone::Overlay, a11y, face).layer(self.mcx.layer)
    }

    /// A collapsible group in the modal's focus scope, whose body `body` draws with its own
    /// [`Ui`] while open.
    pub(super) fn collapsible(
        &mut self,
        suffix: &str,
        title: String,
        open: bool,
        on_toggle: Rc<dyn Fn(bool, &mut App)>,
        body: impl FnOnce(&mut Ui<'_>, &mut App) -> AnyElement,
        cx: &mut App,
    ) -> AnyElement {
        let (theme, mcx, send) = (self.theme, self.mcx, self.send);
        CollapsibleSection::new(mcx.focus_id(suffix).as_str().to_owned(), title)
            .zone(Zone::Overlay)
            .layer(mcx.layer)
            .expanded(open)
            .on_toggle(move |next, _, cx| on_toggle(next, cx))
            .body(move |focus, window, cx| {
                let mut ui = Ui {
                    theme,
                    mcx,
                    focus,
                    window,
                    send,
                };
                body(&mut ui, cx)
            })
            .build(self.focus, self.window, cx)
    }

    pub(super) fn button(
        &mut self,
        suffix: &str,
        label: &str,
        variant: ButtonVariant,
        disabled: bool,
        intent: MigrationIntent,
        cx: &mut App,
    ) -> AnyElement {
        let send = self.send.clone();
        self.action(
            suffix,
            label,
            variant,
            disabled,
            move |cx| send(intent.clone(), cx),
            cx,
        )
    }

    fn action(
        &mut self,
        suffix: &str,
        label: &str,
        variant: ButtonVariant,
        disabled: bool,
        on_activate: impl Fn(&mut App) + 'static,
        cx: &mut App,
    ) -> AnyElement {
        let face = styles::button(self.theme, variant, ButtonSize::Compact)
            .apply(div().id("button-face"), !disabled)
            .flex()
            .items_center()
            .min_h(self.theme.length(LengthToken::TouchTargetMin))
            .when(disabled, |el| el.opacity(0.5))
            .child(label.to_owned());
        self.focusable(suffix, A11y::new(Role::Button, label.to_owned()), face)
            .disabled(disabled)
            .on_activate(move |_, cx| on_activate(cx))
            .build(self.focus, self.window, cx)
    }

    pub(super) fn checkbox(
        &mut self,
        suffix: &str,
        name: String,
        checked: bool,
        disabled: bool,
        intent: MigrationIntent,
        cx: &mut App,
    ) -> AnyElement {
        let theme = self.theme;
        let face = div()
            .flex()
            .items_center()
            .justify_center()
            .size(theme.length(LengthToken::TouchTargetMin))
            .child(
                div()
                    .size(theme.scaled(18.0))
                    .rounded(theme.scaled(4.0))
                    .border(theme.scaled(2.0))
                    .border_color(theme.color(ColorToken::BorderStrong))
                    .when(checked, |el| {
                        el.bg(theme.color(ColorToken::Accent))
                            .border_color(theme.color(ColorToken::Accent))
                    }),
            );
        let send = self.send.clone();
        self.focusable(suffix, A11y::new(Role::Checkbox, name), face)
            .disabled(disabled)
            .aria(move |el| {
                el.aria_toggled(if checked {
                    Toggled::True
                } else {
                    Toggled::False
                })
            })
            .on_activate(move |_, cx| send(intent.clone(), cx))
            .build(self.focus, self.window, cx)
    }
}

pub(super) fn plural(count: usize) -> &'static str {
    if count == 1 {
        ""
    } else {
        "s"
    }
}
