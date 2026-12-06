//! What the MangoHud and gamescope panels (the launch sub-tabs and the
//! profile editor's Trainer gamescope) share about a host capability
//! (Classic `useCapabilityGate`): the cached readiness snapshot loaded once
//! ([`HostCapabilities`], never a probe on render), the banner's actions
//! ([`CapabilityActions`]: "Copy install command" and "Open docs") and the
//! banner itself ([`banner`]).

use std::rc::Rc;

use crosshook_view_model::launch::options::capability::{COPY_INSTALL, OPEN_DOCS};
use crosshook_view_model::launch::options::{CapabilityGate, CapabilityStatus};
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::overlay::Overlays;
use crosshook_widgets::theme::styles::{ButtonVariant, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Context, ElementId, InteractiveElement as _,
    IntoElement, ParentElement as _, Styled as _, Window,
};

use super::section::{self, button};
use crosshook_view_model::ServiceError;

use crate::bridge::{call, LaunchOptionsPort, LocalFuture};
use crate::platform::clipboard::Clipboard;
use crate::platform::links::{open_link, ExternalLinks};

/// The host capabilities of the cached readiness snapshot, asked for once.
#[derive(Default)]
pub(crate) struct HostCapabilities {
    list: Rc<[CapabilityStatus]>,
    requested: bool,
    /// The last request failed: asked again only by [`Self::retry_failed`],
    /// never by a render.
    failed: bool,
}

impl HostCapabilities {
    /// The gate of capability `id`; unavailable until the snapshot answered.
    pub(crate) fn gate(&self, id: &str) -> CapabilityGate {
        CapabilityGate::of(id, &self.list)
    }

    /// Asks `port` for the snapshot for a newly shown profile: unless it was
    /// asked for already, or again when the last request failed (so the
    /// panel does not stay locked). `slot` finds this list on the view.
    pub(super) fn ensure<V: 'static>(
        view: &mut V,
        slot: fn(&mut V) -> &mut Self,
        port: &dyn LaunchOptionsPort,
        cx: &mut Context<V>,
    ) {
        slot(view).retry_failed();
        Self::ensure_with(view, slot, || port.capabilities(), cx);
    }

    /// Lets the next [`Self::ensure_with`] ask again after a failed request.
    /// Call it on an event (another profile shown), never per frame: the
    /// snapshot read can fall back to a host probe.
    pub(crate) fn retry_failed(&mut self) {
        if std::mem::take(&mut self.failed) {
            self.requested = false;
        }
    }

    /// Asks for the snapshot once over any source: `load` is called only when
    /// the list is asked for. A failure leaves the list empty (every
    /// capability then reads unavailable) until [`Self::retry_failed`], so
    /// calling this every frame never repeats a failing request.
    pub(crate) fn ensure_with<V: 'static>(
        view: &mut V,
        slot: fn(&mut V) -> &mut Self,
        load: impl FnOnce() -> LocalFuture<Result<Vec<CapabilityStatus>, ServiceError>>,
        cx: &mut Context<V>,
    ) {
        if std::mem::replace(&mut slot(view).requested, true) {
            return;
        }
        call(cx, load(), move |view: &mut V, result, cx| {
            let this = slot(view);
            match result {
                Ok(list) => this.list = Rc::from(list),
                Err(_) => this.failed = true,
            }
            cx.notify();
        })
        .detach();
    }
}

/// Where the banner's actions go: the clipboard, and the portal links with
/// the overlays their failure toast opens in.
pub(crate) struct CapabilityActions {
    clipboard: Rc<dyn Clipboard>,
    links: Option<Rc<dyn ExternalLinks>>,
    overlays: Option<Overlays>,
}

impl CapabilityActions {
    /// The actions over the host's seams.
    pub(crate) fn new(
        clipboard: Rc<dyn Clipboard>,
        links: Option<Rc<dyn ExternalLinks>>,
        overlays: Option<Overlays>,
    ) -> Self {
        Self {
            clipboard,
            links,
            overlays,
        }
    }

    /// "Copy install command": `gate`'s command onto the clipboard.
    pub(crate) fn copy_install_command(&self, gate: &CapabilityGate, cx: &mut App) {
        if let Some(command) = &gate.install_command {
            self.clipboard.write_text(command, cx);
        }
    }

    /// Whether "Open docs" can open anything.
    pub(crate) fn can_open_docs(&self) -> bool {
        self.links.is_some() && self.overlays.is_some()
    }

    /// "Open docs": `gate`'s allow-listed link through the portal.
    pub(crate) fn open_docs(&self, gate: &CapabilityGate, cx: &mut App) {
        if let (Some(url), Some(links), Some(overlays)) = (
            gate.docs_url.clone(),
            self.links.clone(),
            self.overlays.as_ref(),
        ) {
            open_link(links, overlays, url, cx).detach();
        }
    }
}

/// The capability banner (warning while unavailable, else info) with its
/// actions; `None` without a rationale (Classic drops a blank one). Selector
/// and banner id `<prefix>.capability`, buttons `<prefix>.copy_install` and
/// `<prefix>.open_docs`; "Open docs" only when `on_open_docs` is given.
#[allow(clippy::too_many_arguments)]
pub(super) fn banner(
    theme: &Theme,
    prefix: &str,
    gate: &CapabilityGate,
    on_copy_install: Rc<dyn Fn(&mut App)>,
    on_open_docs: Option<Rc<dyn Fn(&mut App)>>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let rationale = gate.rationale.as_deref()?;
    let tone = if gate.unavailable {
        Tone::Warning
    } else {
        Tone::Info
    };
    let mut actions = Vec::new();
    if gate.install_command.is_some() {
        actions.push(button(
            theme,
            FocusId::new(format!("{prefix}.copy_install")),
            COPY_INSTALL,
            ButtonVariant::Ghost,
            true,
            move |_, cx| on_copy_install(cx),
            focus,
            window,
            cx,
        ));
    }
    if let Some(open) = on_open_docs.filter(|_| gate.docs_url.is_some()) {
        actions.push(button(
            theme,
            FocusId::new(format!("{prefix}.open_docs")),
            OPEN_DOCS,
            ButtonVariant::Ghost,
            true,
            move |_, cx| open(cx),
            focus,
            window,
            cx,
        ));
    }
    let id = format!("{prefix}.capability");
    let selector = id.clone();
    Some(
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(8.0))
            .debug_selector(move || selector.clone())
            .child(if gate.unavailable {
                // Classic's `role="alert"` while unavailable, else `"note"`.
                section::alert_banner(theme, ElementId::Name(id.into()), rationale, tone, cx)
            } else {
                section::banner(theme, ElementId::Name(id.into()), rationale, tone)
            })
            .when(!actions.is_empty(), |block| {
                block.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(theme.spacing(8.0))
                        .children(actions),
                )
            })
            .into_any_element(),
    )
}
