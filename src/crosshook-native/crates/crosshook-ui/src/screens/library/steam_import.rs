//! Import from Steam (Classic `useSteamImportFlow.ts`, `LibrarySteamImportDialog.tsx` and
//! `SteamImportModal.tsx`): the toolbar's and the empty library's buttons open a dialog that
//! scans the installed Steam libraries, lists the games to review and imports the selected ones.
//!
//! The flow's state is the pure [`SteamImportModel`]; this module runs its effects through the
//! host's [`SteamImportPort`] (the bridge's `AppSteamImport` in production), keeps the overlay
//! in step with it, and draws the dialog (`steam_import_rows` draws the review and the summary).
//! Imported profiles are written by the service through `ProfileWriter`; its `profiles-changed`
//! event reloads the Library, so nothing here refreshes by hand. Focus is trapped by the overlay
//! layer, which returns it to the button that opened the dialog.

use std::cell::Cell;
use std::rc::Rc;

use crosshook_view_model::library::steam_import::{
    SteamImportEffect, SteamImportIntent, SteamImportModel, SteamImportStage, SCANNING_TEXT, TITLE,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind, ViewModel as _};
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::overlay::{
    Announcer, DialogRole, DismissPolicy, ModalCx, ModalId, ModalSpec, Politeness,
};
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Context, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, WeakEntity, Window,
};

use super::states::EMPTY_IMPORT_STEAM_ID as EMPTY_LIBRARY_ID;
use super::toolbar::IMPORT_STEAM_ID;
use super::{steam_import_rows, AddGameFn, LibraryScreen};
use crate::bridge::{call, SteamImportPort};
use crate::screens::profiles::dialogs;

/// Focus suffix of Select all.
pub const SELECT_ALL: &str = "select-all";
/// Focus suffix of Clear all.
pub const CLEAR_ALL: &str = "clear-all";
/// Focus suffix of Import.
pub const CONFIRM: &str = "import";
/// Focus suffix of Cancel, and of Close on the summary.
pub const CLOSE: &str = "close";
/// Focus suffix of the Skipped disclosure.
pub const SKIPPED: &str = "skipped";
/// Focus suffix of the Diagnostics disclosure.
pub const DIAGNOSTICS: &str = "diagnostics";

/// Focus suffix of the checkbox of the game with `app_id`.
pub fn row_suffix(app_id: &str) -> String {
    format!("row.{app_id}")
}

/// The screen's Import from Steam dialog: the port, the flow and the overlay showing it.
pub(super) struct Slot {
    port: Option<Rc<dyn SteamImportPort>>,
    pub(super) model: SteamImportModel,
    modal: Option<ModalId>,
    pub(super) scroll: ScrollHandle,
    /// Whether the Skipped and Diagnostics disclosures are open (Classic `<details>`, closed
    /// on every opening).
    pub(super) skipped_open: Rc<Cell<bool>>,
    pub(super) diagnostics_open: Rc<Cell<bool>>,
    /// Whether this stage already asked for one frame to put focus back on Cancel or Close.
    focus_retry: Rc<Cell<bool>>,
    /// The button that opened the dialog.
    opener: Option<&'static str>,
    /// A control to focus on the next frame: the toolbar's Import from Steam, when the empty
    /// library's button opened the dialog and is gone once it closes (Classic
    /// `importButtonRef` fallback).
    pub(super) refocus: Option<&'static str>,
    /// The refocus to apply once the overlay has closed and restored its own focus.
    pending_refocus: Option<&'static str>,
    /// Speaks each stage and selection change (the window's `a11y::Announcer`); `None` is
    /// silent. gpui has no live-region API, so this stands in for Classic's `role="status"`.
    announcer: Option<Rc<dyn Announcer>>,
    /// The status and the error last announced, so an unchanged one says nothing again.
    announced_status: Option<String>,
    announced_error: Option<String>,
}

impl Slot {
    pub(super) fn new(port: Option<Rc<dyn SteamImportPort>>) -> Self {
        Self {
            port,
            model: SteamImportModel::new(),
            modal: None,
            scroll: ScrollHandle::new(),
            skipped_open: Rc::default(),
            diagnostics_open: Rc::default(),
            focus_retry: Rc::default(),
            opener: None,
            refocus: None,
            pending_refocus: None,
            announcer: None,
            announced_status: None,
            announced_error: None,
        }
    }
}

/// The action of the Import from Steam button `opener`: opens the dialog. `None` (a disabled
/// seam) when the host gave the Library no port.
pub(super) fn open_action(
    screen: &Entity<LibraryScreen>,
    opener: &'static str,
    cx: &App,
) -> Option<AddGameFn> {
    screen.read(cx).steam_import.port.as_ref()?;
    let weak = screen.downgrade();
    Some(Rc::new(move |_, cx| {
        weak.update(cx, |screen, cx| {
            if !screen.steam_import.model.dialog_open() {
                screen.steam_import.opener = Some(opener);
            }
            screen.send_steam_import(SteamImportIntent::Open, cx);
        })
        .ok();
    }))
}

/// Applies a pending refocus (see [`Slot::refocus`]) on the frame being built. The focus layer
/// runs a request at the start of the next frame, so one more frame is asked for.
pub(super) fn apply_refocus(
    screen: &Entity<LibraryScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) {
    let pending = screen.update(cx, |screen, _| screen.steam_import.refocus.take());
    if let Some(id) = pending {
        focus.request_focus_and_reveal(FocusId::from(id));
        window.defer(cx, |window, _| window.refresh());
    }
}

fn unavailable() -> ServiceError {
    ServiceError::new(
        ServiceErrorKind::Unavailable,
        "Steam import is not available in this build.",
    )
}

impl LibraryScreen {
    /// The Import from Steam flow, for tests.
    pub fn steam_import_model(&self) -> &SteamImportModel {
        &self.steam_import.model
    }

    /// Speaks the Import from Steam dialog's stages and selection count through `announcer`
    /// (the shell's polite live region, YAN-3124).
    pub fn set_announcer(&mut self, announcer: Rc<dyn Announcer>) {
        self.steam_import.announcer = Some(announcer);
    }

    /// Reduces `intent`, runs its effects and keeps the overlay in step.
    pub(crate) fn send_steam_import(&mut self, intent: SteamImportIntent, cx: &mut Context<Self>) {
        let opening = intent == SteamImportIntent::Open && !self.steam_import.model.dialog_open();
        let stage = self.steam_import.model.stage();
        let effects = self.steam_import.model.reduce(intent);
        self.announce_steam_import(cx);
        if stage != SteamImportStage::Idle && !self.steam_import.model.dialog_open() {
            let opener = self.steam_import.opener.take();
            if opener == Some(EMPTY_LIBRARY_ID) && !self.vm.has_no_profiles() {
                self.steam_import.pending_refocus = Some(IMPORT_STEAM_ID);
            }
        }
        if opening {
            self.steam_import.skipped_open.set(false);
            self.steam_import.diagnostics_open.set(false);
        }
        if self.steam_import.model.stage() != stage {
            self.steam_import.focus_retry.set(false);
        }
        for effect in effects {
            self.steam_import_effect(effect, cx);
        }
        self.sync_steam_import_modal(cx);
        cx.notify();
    }

    /// Announces a new error or per-game failure (assertive, Classic `role="alert"`) and a changed status (polite,
    /// Classic `role="status"`). Rapid toggles do not queue: the shell's announcer shows at most
    /// one polite message per interval and a newer waiting message replaces the older one.
    fn announce_steam_import(&mut self, cx: &mut Context<Self>) {
        let model = &self.steam_import.model;
        let error = model.alert();
        let status = model.announcement();
        let slot = &mut self.steam_import;
        let new_error = (error != slot.announced_error)
            .then(|| error.clone())
            .flatten();
        let new_status = (status != slot.announced_status)
            .then(|| status.clone())
            .flatten();
        slot.announced_error = error;
        slot.announced_status = status;
        let Some(announcer) = slot.announcer.clone() else {
            return;
        };
        if let Some(error) = new_error {
            announcer.announce(&error, Politeness::Assertive, cx);
        }
        if let Some(status) = new_status {
            announcer.announce(&status, Politeness::Polite, cx);
        }
    }

    fn steam_import_effect(&mut self, effect: SteamImportEffect, cx: &mut Context<Self>) {
        let port = self.steam_import.port.clone();
        match effect {
            SteamImportEffect::Scan { request } => {
                let Some(port) = port else {
                    let result = Err(unavailable());
                    self.send_steam_import(SteamImportIntent::Scanned { request, result }, cx);
                    return;
                };
                call(cx, port.scan(), move |screen, result, cx| {
                    screen.send_steam_import(SteamImportIntent::Scanned { request, result }, cx);
                })
                .detach();
            }
            SteamImportEffect::Import { request, app_ids } => {
                let Some(port) = port else {
                    let result = Err(unavailable());
                    self.send_steam_import(SteamImportIntent::Imported { request, result }, cx);
                    return;
                };
                call(cx, port.import(app_ids), move |screen, result, cx| {
                    screen.send_steam_import(SteamImportIntent::Imported { request, result }, cx);
                })
                .detach();
            }
        }
    }

    /// Opens or closes the overlay to match the model, including after a dismissal the overlay
    /// host started itself.
    fn sync_steam_import_modal(&mut self, cx: &mut Context<Self>) {
        match (
            self.steam_import.model.dialog_open(),
            self.steam_import.modal,
        ) {
            (true, None) => self.open_steam_import_modal(cx),
            (false, Some(id)) => {
                self.steam_import.modal = None;
                let overlays = self.overlays.clone();
                let refocus = self.steam_import.pending_refocus.take();
                let weak = cx.weak_entity();
                cx.defer(move |cx| {
                    overlays.close(id, cx);
                    if refocus.is_some() {
                        weak.update(cx, |screen, cx| {
                            screen.steam_import.refocus = refocus;
                            cx.notify();
                        })
                        .ok();
                    }
                });
            }
            // The overlay host closed it already (and restored its focus).
            (false, None) => {
                if let Some(refocus) = self.steam_import.pending_refocus.take() {
                    self.steam_import.refocus = Some(refocus);
                }
            }
            _ => {}
        }
    }

    fn open_steam_import_modal(&mut self, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let request = weak.clone();
        let dismiss = weak.clone();
        let spec = ModalSpec::new(TITLE)
            .role(DialogRole::Dialog)
            .dismiss(DismissPolicy::DIALOG)
            .width(720.0)
            .initial_focus(CLOSE)
            .on_dismiss_request(move |_, _, cx| {
                request
                    .update(cx, |screen, cx| {
                        screen.send_steam_import(SteamImportIntent::Close, cx);
                    })
                    .ok();
            })
            .on_dismiss(move |id, _, _, cx| {
                dismiss
                    .update(cx, |screen, cx| {
                        // A dismissal reported after the flow closed and reopened belongs to
                        // the old overlay: it must not close the new one.
                        if screen.steam_import.modal != Some(id) {
                            return;
                        }
                        screen.steam_import.modal = None;
                        screen.send_steam_import(SteamImportIntent::Close, cx);
                    })
                    .ok();
            });
        let opened = self.overlays.open_modal(
            spec,
            move |mcx, focus, window, cx| content(&weak, mcx, focus, window, cx),
            cx,
        );
        match opened {
            Some(id) => self.steam_import.modal = Some(id),
            // The overlay stack is full: close the flow rather than run it unseen. An import in
            // flight cannot close; its answer still lands and the next sync retries the overlay.
            None if self.steam_import.model.can_close() => {
                let weak = cx.weak_entity();
                cx.defer(move |cx| {
                    weak.update(cx, |screen, cx| {
                        screen.send_steam_import(SteamImportIntent::Close, cx);
                    })
                    .ok();
                });
            }
            None => tracing::warn!("Import from Steam dialog could not reopen during an import"),
        }
    }
}

/// Runs `intent` on the screen behind `weak`, from a control in the dialog.
pub(super) fn sender(
    weak: &WeakEntity<LibraryScreen>,
    intent: SteamImportIntent,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let weak = weak.clone();
    move |_, cx| {
        weak.update(cx, |screen, cx| {
            screen.send_steam_import(intent.clone(), cx);
        })
        .ok();
    }
}

fn content(
    weak: &WeakEntity<LibraryScreen>,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Some(screen) = weak.upgrade() else {
        return div().into_any_element();
    };
    let (model, scroll, focus_retry) = screen.read_with(cx, |screen, _| {
        let slot = &screen.steam_import;
        (
            slot.model.clone(),
            slot.scroll.clone(),
            slot.focus_retry.clone(),
        )
    });
    let theme = Theme::global(cx).clone();
    let prefix = mcx.focus_id("").as_str().to_owned();
    focus.track_scroll_on_layer(&scroll, mcx.layer, move |id| {
        id.as_str().starts_with(&prefix)
    });

    let body = match model.stage() {
        SteamImportStage::Scanning => {
            status(&theme, "library.steam-import.scanning", SCANNING_TEXT, cx)
        }
        SteamImportStage::Importing => status(
            &theme,
            "library.steam-import.importing",
            model.importing_text(),
            cx,
        ),
        SteamImportStage::Results => steam_import_rows::summary(&theme, &model, cx),
        _ => steam_import_rows::review(weak, &screen, &model, mcx, focus, window, cx),
    };
    let body = div()
        .id("library.steam-import.body")
        .max_h(theme.scaled(440.0))
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .child(body);

    let results = model.stage() == SteamImportStage::Results;
    let close = dialogs::button(
        mcx,
        focus,
        CLOSE,
        if results { "Close" } else { "Cancel" },
        if results {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Secondary
        },
        model.can_close(),
        sender(weak, SteamImportIntent::Close),
        window,
        cx,
    );
    let mut buttons = vec![close];
    if !results {
        buttons.push(dialogs::button(
            mcx,
            focus,
            CONFIRM,
            &model.import_button_label(),
            ButtonVariant::Primary,
            model.can_import(),
            sender(weak, SteamImportIntent::ConfirmImport),
            window,
            cx,
        ));
    }
    if model.can_close() && focus.zones().focused().is_none() {
        // Importing disables both footer buttons, so focus has nowhere to stay; once the
        // summary (or, after a failed import, the review) draws Close or Cancel, put it there
        // (Classic focuses Close, or the heading on an error). One deferred frame is enough for
        // the button to join the registry; never refresh again if another modal blocks focus.
        if !focus.focus(&mcx.focus_id(CLOSE), window, cx) && !focus_retry.replace(true) {
            window.defer(cx, |window, _| window.refresh());
        }
    }

    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .child(
            styles::text(&theme, TextRole::Eyebrow)
                .apply(div())
                .child("Library"),
        )
        .child(
            styles::text(&theme, TextRole::Heading)
                .apply(div())
                .child(TITLE),
        )
        .children(model.counts_text().map(|counts| {
            styles::text(&theme, TextRole::Muted)
                .apply(div())
                .child(counts)
        }))
        .child(body)
        .child(
            div()
                .flex()
                .justify_end()
                .gap(theme.spacing(8.0))
                .children(buttons),
        )
        .into_any_element()
}

/// The scanning or importing line, muted.
fn status(theme: &Theme, id: &'static str, text: impl Into<SharedString>, cx: &App) -> AnyElement {
    styles::text(theme, TextRole::Muted)
        .apply(status_node(id, text, cx))
        .py(theme.spacing(8.0))
        .into_any_element()
}

/// A status line (Classic `role="status"`) named after its text, so a screen reader reads it
/// when it reaches the node; changes are spoken through the announcer.
pub(super) fn status_node(
    id: &'static str,
    text: impl Into<SharedString>,
    cx: &App,
) -> Stateful<gpui::Div> {
    let text = text.into();
    let element = div()
        .id(id)
        .role(gpui::Role::Status)
        .aria_label(text.clone())
        .child(text);
    #[cfg(any(test, feature = "test-support"))]
    crosshook_widgets::a11y::snapshot::record_element(id.to_owned(), None, &element, false, cx);
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = cx;
    element
}
