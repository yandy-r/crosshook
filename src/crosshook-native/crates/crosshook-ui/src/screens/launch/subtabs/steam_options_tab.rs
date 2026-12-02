//! The Steam Options sub-tab: the generated Steam launch options line for the
//! shown profile, with the Environment and Command Arguments tabs' current
//! records (unsaved edits included, as Classic's in-memory profile has them),
//! its capability advisories and Copy.
//!
//! Parity oracle: React `SteamLaunchOptionsPanel.tsx`. The line is
//! recomputed on the app runtime (`LaunchOptionsPort::steam_preview`), after
//! a short debounce whenever the inputs change; only the newest result lands
//! (the view-model's generation). Copy goes through the clipboard seam, shows
//! "Copied" for two seconds and confirms with a toast. Nothing persists.

use std::rc::Rc;
use std::time::Duration;

use crosshook_view_model::launch::options::steam_options::COPY_LABEL_HOLD_MS;
use crosshook_view_model::launch::options::{
    SteamOptionsEffect, SteamOptionsIntent, SteamOptionsState,
};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::overlay::{Overlays, ToastSpec};
use gpui::{Context, Task};

use crate::bridge::{call, LaunchOptionsPort, SteamPreviewRequest};
use crate::platform::clipboard::Clipboard;

mod view;

pub(super) use view::build;

/// How long the inputs must stay put before the line is recomputed.
pub const PREVIEW_DEBOUNCE: Duration = Duration::from_millis(150);

/// The Steam Options sub-tab of one profile.
pub struct SteamOptionsTab {
    port: Rc<dyn LaunchOptionsPort>,
    clipboard: Rc<dyn Clipboard>,
    overlays: Option<Overlays>,
    state: SteamOptionsState,
    /// The inputs of the preview on screen (or about to be).
    request: Option<SteamPreviewRequest>,
    debounce: Option<Task<()>>,
    copy_reset: Option<Task<()>>,
}

impl SteamOptionsTab {
    /// An idle tab over `port`.
    pub fn new(
        port: Rc<dyn LaunchOptionsPort>,
        clipboard: Rc<dyn Clipboard>,
        overlays: Option<Overlays>,
    ) -> Self {
        Self {
            port,
            clipboard,
            overlays,
            state: SteamOptionsState::default(),
            request: None,
            debounce: None,
            copy_reset: None,
        }
    }

    /// The view-model.
    pub fn state(&self) -> &SteamOptionsState {
        &self.state
    }

    /// The inputs changed to `request` (`None`: no profile shown). The same
    /// inputs again do nothing; new ones recompute after [`PREVIEW_DEBOUNCE`].
    pub fn sync(&mut self, request: Option<SteamPreviewRequest>, cx: &mut Context<Self>) {
        if request == self.request {
            return;
        }
        self.request = request;
        self.schedule(cx);
    }

    /// Recomputes for the same inputs (the profile changed on disk).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.request.is_some() {
            self.schedule(cx);
        }
    }

    fn schedule(&mut self, cx: &mut Context<Self>) {
        if self.request.is_none() {
            self.debounce = None;
            self.state.reduce(SteamOptionsIntent::Clear);
            cx.notify();
            return;
        }
        // The preview reads "Generating…" from the first change on.
        self.state.reduce(SteamOptionsIntent::Begin);
        self.debounce = Some(cx.spawn(async move |tab, cx| {
            cx.background_executor().timer(PREVIEW_DEBOUNCE).await;
            tab.update(cx, Self::run).ok();
        }));
        cx.notify();
    }

    fn run(&mut self, cx: &mut Context<Self>) {
        self.debounce = None;
        let Some(request) = self.request.clone() else {
            return;
        };
        let Some(SteamOptionsEffect::Preview { generation }) =
            self.state.reduce(SteamOptionsIntent::Begin).pop()
        else {
            return;
        };
        call(
            cx,
            self.port.steam_preview(request),
            move |tab: &mut Self, result, cx| {
                tab.state
                    .reduce(SteamOptionsIntent::Finish { generation, result });
                cx.notify();
            },
        )
        .detach();
    }

    /// "Copy": the line goes to the clipboard, the label reads "Copied" for
    /// two seconds and a toast confirms it.
    pub fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(line) = self.state.copyable().map(str::to_owned) else {
            return;
        };
        self.clipboard.write_text(&line, cx);
        let Some(SteamOptionsEffect::HoldCopyLabel { token }) = self
            .state
            .reduce(SteamOptionsIntent::Copied { ok: true })
            .pop()
        else {
            return;
        };
        if let Some(overlays) = &self.overlays {
            overlays.toast(ToastSpec::success("Steam launch options copied"), cx);
        }
        self.copy_reset = Some(cx.spawn(async move |tab, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(COPY_LABEL_HOLD_MS))
                .await;
            tab.update(cx, |tab, cx| {
                tab.state
                    .reduce(SteamOptionsIntent::ResetCopyLabel { token });
                tab.copy_reset = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}
