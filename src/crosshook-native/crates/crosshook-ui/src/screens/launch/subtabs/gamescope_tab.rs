//! The Gamescope sub-tab: the per-profile `launch.gamescope` config,
//! autosaved through [`RecordTab`] as a section save (no health
//! invalidation), drawn by the shared [`GamescopeForm`]. The section around
//! it is in [`view`].
//!
//! Parity oracle: React `GamescopeTabContent.tsx`, `GamescopeConfigPanel.tsx`
//! and `useGamescopeAutosaveEffect` (`profile_save_gamescope_config`).
//!
//! - **Capabilities** (the cached readiness snapshot, never probed on render)
//!   load on the first profile; a failed load is asked again for the next one.
//! - **Edits** change the draft on the same frame; the body's controls are
//!   inert while the config is off or the host lacks gamescope. Number text
//!   that does not parse shows an inline error and is not saved.
//! - **Session warning.** The host passes whether the session runs inside
//!   gamescope, from the shell's platform facts (never a probe here).

mod view;

pub(super) use view::build;

use std::rc::Rc;

use crosshook_view_model::launch::options::gamescope::CAPABILITY_ID;
use crosshook_view_model::launch::options::{
    CapabilityGate, GamescopeEdit, GamescopeRecord, GamescopeText,
};
#[cfg(test)]
use crosshook_view_model::launch::options::{GamescopeFilter, GamescopeFlag, ResolutionTarget};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::{AutosaveSection, RevisionHash};
use crosshook_view_model::ServiceError;
use crosshook_widgets::overlay::Overlays;
use gpui::{Context, Window};

use super::capability::{CapabilityActions, HostCapabilities};
use super::gamescope_form::{
    GamescopeControls, GamescopeFormState, GamescopeSection, GamescopeSections, GamescopeTexts,
};
use super::record_tab::{RecordSpec, RecordTab};
use crate::bridge::{
    gamescope_revision, GamescopeLoad, GamescopeSaveJob, GamescopeSaveOutcome, LaunchOptionsPort,
    LocalFuture, ProfileBase,
};
use crate::platform::clipboard::Clipboard;
use crate::platform::links::ExternalLinks;

/// The gamescope section of [`RecordTab`].
pub struct GamescopeSpec;

impl RecordSpec for GamescopeSpec {
    type Record = GamescopeRecord;
    type Extra = GamescopeExtra;
    const SECTION: AutosaveSection = AutosaveSection::Gamescope;
    const NOUN: &'static str = "gamescope config";

    fn load(
        port: &dyn LaunchOptionsPort,
        name: String,
    ) -> LocalFuture<Result<GamescopeLoad, ServiceError>> {
        port.load_gamescope(name)
    }

    fn save(
        port: &dyn LaunchOptionsPort,
        job: GamescopeSaveJob,
    ) -> LocalFuture<GamescopeSaveOutcome> {
        port.save_gamescope(job)
    }

    fn revision(base: &ProfileBase, record: &GamescopeRecord) -> RevisionHash {
        gamescope_revision(base, record)
    }
}

/// The Gamescope sub-tab of one profile.
pub type GamescopeTab = RecordTab<GamescopeSpec>;

/// What only the Gamescope tab keeps.
pub struct GamescopeExtra {
    capabilities: HostCapabilities,
    /// Inside a gamescope session (the shell's platform facts).
    inside_session: bool,
    actions: CapabilityActions,
    form: GamescopeFormState,
}

impl GamescopeTab {
    /// An idle tab over `port`; the capabilities load on the first profile.
    pub fn new(
        port: Rc<dyn LaunchOptionsPort>,
        clipboard: Rc<dyn Clipboard>,
        links: Option<Rc<dyn ExternalLinks>>,
        overlays: Option<Overlays>,
        cx: &mut Context<Self>,
    ) -> Self {
        let extra = GamescopeExtra {
            capabilities: HostCapabilities::default(),
            inside_session: false,
            actions: CapabilityActions::new(clipboard, links, overlays),
            form: GamescopeFormState::default(),
        };
        Self::with_extra(port, extra, cx)
    }

    /// Shows `profile` (see [`RecordTab::sync_profile`]), loading the
    /// capabilities on the first one.
    pub fn sync(&mut self, profile: Option<(String, LaunchMethod)>, cx: &mut Context<Self>) {
        if profile.is_some() {
            let port = self.port.clone();
            HostCapabilities::ensure(self, |tab| &mut tab.extra.capabilities, port.as_ref(), cx);
        }
        if profile.as_ref().map(|(name, _)| name.trim()) != self.profile() {
            self.extra.form.forget_profile();
        }
        self.sync_profile(profile, cx);
    }

    /// The `gamescope` capability's gate.
    pub fn gate(&self) -> CapabilityGate {
        self.extra.capabilities.gate(CAPABILITY_ID)
    }

    /// Whether the session runs inside gamescope.
    pub fn inside_session(&self) -> bool {
        self.extra.inside_session
    }

    /// The host's report of the platform facts' gamescope session flag.
    pub fn set_inside_session(&mut self, inside: bool, cx: &mut Context<Self>) {
        if self.extra.inside_session != inside {
            self.extra.inside_session = inside;
            cx.notify();
        }
    }

    /// The session warning the panel shows now, if any.
    pub fn session_warning(&self) -> Option<&'static str> {
        self.draft()?.session_warning(self.extra.inside_session)
    }

    /// Whether the body's controls take edits: loaded, no switch waiting, the
    /// config on and gamescope available.
    pub fn body_editable(&self) -> bool {
        self.switching().is_none()
            && self
                .draft()
                .is_some_and(|record| !record.body_disabled(&self.gate()))
    }

    /// A control of the form asked for `edit`: the draft changes on this
    /// frame (or the typed text shows its error) and the write runs later.
    pub fn apply(&mut self, edit: GamescopeEdit, cx: &mut Context<Self>) {
        if self.switching().is_some() {
            return;
        }
        let draft = self.draft().cloned();
        let gate = self.gate();
        let mut form = std::mem::take(&mut self.extra.form);
        let changed = form.edit(draft.as_ref(), &gate, edit, |next| {
            self.edit(next, cx);
            self.draft().cloned()
        });
        self.extra.form = form;
        if changed {
            cx.notify();
        }
    }

    /// "Enable gamescope compositor wrapper".
    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.apply(GamescopeEdit::Enabled(enabled), cx);
    }

    #[cfg(test)]
    /// A resolution preset select (`""` is "Custom", which clears the size).
    pub fn choose_resolution(
        &mut self,
        target: ResolutionTarget,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        self.apply(
            GamescopeEdit::ResolutionPreset(target, value.to_owned()),
            cx,
        );
    }

    /// A text field's new text.
    pub fn set_text(&mut self, field: GamescopeText, text: String, cx: &mut Context<Self>) {
        self.apply(GamescopeEdit::Text(field, text), cx);
    }

    #[cfg(test)]
    /// The upscale filter select.
    pub fn choose_filter(&mut self, filter: Option<GamescopeFilter>, cx: &mut Context<Self>) {
        self.apply(GamescopeEdit::Filter(filter), cx);
    }

    #[cfg(test)]
    /// A check box.
    pub fn set_flag(&mut self, flag: GamescopeFlag, on: bool, cx: &mut Context<Self>) {
        self.apply(GamescopeEdit::Flag(flag, on), cx);
    }

    /// `field`'s text and error as drawn.
    pub fn field(&self, field: GamescopeText) -> (String, Option<&'static str>) {
        self.extra.form.text(field, self.draft())
    }

    /// Every text field's text and error as drawn.
    pub(super) fn texts(&self) -> GamescopeTexts {
        self.extra.form.texts(self.draft())
    }

    /// "Copy install command".
    pub fn copy_install_command(&mut self, cx: &mut Context<Self>) {
        self.extra.actions.copy_install_command(&self.gate(), cx);
    }

    /// Whether "Open docs" can open anything.
    pub fn can_open_docs(&self) -> bool {
        self.extra.actions.can_open_docs()
    }

    /// "Open docs": the allow-listed link through the portal.
    pub fn open_docs(&mut self, cx: &mut Context<Self>) {
        self.extra.actions.open_docs(&self.gate(), cx);
    }

    /// Which collapsible sections are open for `record`.
    pub(super) fn sections(&mut self, record: &GamescopeRecord) -> GamescopeSections {
        self.extra.form.sections(record)
    }

    /// The user toggled a collapsible section.
    pub fn set_section(&mut self, section: GamescopeSection, open: bool, cx: &mut Context<Self>) {
        self.extra.form.set_section(section, open);
        cx.notify();
    }

    /// The form's control states, created on first draw.
    pub(super) fn controls(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> GamescopeControls {
        self.extra.form.controls(window, cx)
    }
}
