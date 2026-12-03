//! The MangoHud sub-tab: the per-profile `launch.mangohud` config, autosaved
//! through [`RecordTab`] as a section save (no health invalidation), with the
//! built-in display presets, the overlay position, the FPS limit and the
//! displayed stats. The drawing is in [`view`].
//!
//! Parity oracle: React `MangoHudTabContent.tsx`, `MangoHudConfigPanel.tsx`
//! and `useMangoHudAutosaveEffect` (`profile_save_mangohud_config`).
//!
//! - **Lists.** The presets and the host capabilities (the cached readiness
//!   snapshot, never probed on render) load once, on the first profile; a
//!   failure leaves them empty (no preset select, no capability banner), as
//!   Classic's hooks do.
//! - **Edits** change the draft on the same frame; the body's controls are
//!   inert while the config is off or the host lacks MangoHud. The FPS limit
//!   is typed text: what does not parse shows an inline error and is not
//!   saved.
//! - **Overlay hint.** The host passes whether the Optimizations tab's draft
//!   enables the MangoHud overlay option, so an unsaved toggle counts.

mod view;

pub(super) use view::build;

use std::rc::Rc;

use crosshook_view_model::launch::options::mangohud::{fps_text, parse_fps_limit, CAPABILITY_ID};
use crosshook_view_model::launch::options::{
    CapabilityGate, MangoHudPosition, MangoHudPreset, MangoHudRecord, MangoHudStat, TypedTexts,
};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::{AutosaveSection, RevisionHash};
use crosshook_view_model::ServiceError;
use crosshook_widgets::collapsible::Disclosure;
use crosshook_widgets::form::{SelectState, TextInputState};
use crosshook_widgets::overlay::Overlays;
use gpui::{AppContext as _, Context, Entity, Window};

use super::capability::{CapabilityActions, HostCapabilities};
use super::record_tab::{RecordSpec, RecordTab};
use crate::bridge::{
    call, mangohud_revision, LaunchOptionsPort, LocalFuture, MangoHudLoad, MangoHudSaveJob,
    MangoHudSaveOutcome, ProfileBase,
};
use crate::platform::clipboard::Clipboard;
use crate::platform::links::ExternalLinks;

/// The MangoHud section of [`RecordTab`].
pub struct MangoHudSpec;

impl RecordSpec for MangoHudSpec {
    type Record = MangoHudRecord;
    type Extra = MangoHudExtra;
    const SECTION: AutosaveSection = AutosaveSection::MangoHud;
    const NOUN: &'static str = "MangoHud config";

    fn load(
        port: &dyn LaunchOptionsPort,
        name: String,
    ) -> LocalFuture<Result<MangoHudLoad, ServiceError>> {
        port.load_mangohud(name)
    }

    fn save(
        port: &dyn LaunchOptionsPort,
        job: MangoHudSaveJob,
    ) -> LocalFuture<MangoHudSaveOutcome> {
        port.save_mangohud(job)
    }

    fn revision(base: &ProfileBase, record: &MangoHudRecord) -> RevisionHash {
        mangohud_revision(base, record)
    }
}

/// The MangoHud sub-tab of one profile.
pub type MangoHudTab = RecordTab<MangoHudSpec>;

/// What only the MangoHud tab keeps.
pub struct MangoHudExtra {
    presets: Rc<[MangoHudPreset]>,
    /// The presets were asked for.
    presets_requested: bool,
    capabilities: HostCapabilities,
    /// Whether the Optimizations draft enables the overlay; `None` while unknown.
    overlay_enabled: Option<bool>,
    actions: CapabilityActions,
    preset_select: Option<Entity<SelectState>>,
    position_select: Option<Entity<SelectState>>,
    fps_input: Option<Entity<TextInputState>>,
    /// The FPS limit as last typed: any other change to the draft (a preset,
    /// a stat, a load, a rollback) drops it.
    typed_fps: TypedTexts<(), MangoHudRecord>,
    /// Whether "Displayed Stats" is open (runtime-only, as in Classic).
    stats_section: Disclosure,
}

impl MangoHudTab {
    /// An idle tab over `port`; the lists load on the first profile.
    pub fn new(
        port: Rc<dyn LaunchOptionsPort>,
        clipboard: Rc<dyn Clipboard>,
        links: Option<Rc<dyn ExternalLinks>>,
        overlays: Option<Overlays>,
        cx: &mut Context<Self>,
    ) -> Self {
        let extra = MangoHudExtra {
            presets: Rc::from(Vec::new()),
            presets_requested: false,
            capabilities: HostCapabilities::default(),
            overlay_enabled: None,
            actions: CapabilityActions::new(clipboard, links, overlays),
            preset_select: None,
            position_select: None,
            fps_input: None,
            typed_fps: TypedTexts::default(),
            stats_section: Disclosure::new(),
        };
        Self::with_extra(port, extra, cx)
    }

    /// Shows `profile` (see [`RecordTab::sync_profile`]), loading the lists
    /// on the first one.
    pub fn sync(&mut self, profile: Option<(String, LaunchMethod)>, cx: &mut Context<Self>) {
        if profile.is_some() {
            self.ensure_lists(cx);
        }
        if profile.as_ref().map(|(name, _)| name.trim()) != self.profile() {
            self.extra.typed_fps.clear();
            self.extra.stats_section.reset();
        }
        self.sync_profile(profile, cx);
    }

    fn ensure_lists(&mut self, cx: &mut Context<Self>) {
        let port = self.port.clone();
        HostCapabilities::ensure(self, |tab| &mut tab.extra.capabilities, port.as_ref(), cx);
        if std::mem::replace(&mut self.extra.presets_requested, true) {
            return;
        }
        call(
            cx,
            self.port.mangohud_presets(),
            |tab: &mut Self, result, cx| {
                tab.extra.presets = Rc::from(result.unwrap_or_default());
                cx.notify();
            },
        )
        .detach();
    }

    /// The built-in presets.
    pub fn presets(&self) -> Rc<[MangoHudPreset]> {
        self.extra.presets.clone()
    }

    /// The `mangohud` capability's gate.
    pub fn gate(&self) -> CapabilityGate {
        self.extra.capabilities.gate(CAPABILITY_ID)
    }

    /// Whether the Optimizations draft enables the overlay; `None` while unknown.
    pub fn overlay_enabled(&self) -> Option<bool> {
        self.extra.overlay_enabled
    }

    /// The host's report of the Optimizations draft's overlay option.
    pub fn set_overlay_enabled(&mut self, enabled: Option<bool>, cx: &mut Context<Self>) {
        if self.extra.overlay_enabled != enabled {
            self.extra.overlay_enabled = enabled;
            cx.notify();
        }
    }

    /// Whether the body's controls take edits: loaded, no switch waiting, the
    /// config on and MangoHud available.
    pub fn body_editable(&self) -> bool {
        self.switching().is_none()
            && self
                .draft()
                .is_some_and(|record| !record.body_disabled(&self.gate()))
    }

    /// Edits the draft with `change`, while the body takes edits.
    fn edit_body(
        &mut self,
        change: impl FnOnce(&MangoHudRecord) -> MangoHudRecord,
        cx: &mut Context<Self>,
    ) {
        if !self.body_editable() {
            return;
        }
        if let Some(next) = self.draft().map(change) {
            self.edit(next, cx);
            self.forget_other_typing();
        }
    }

    /// "Enable per-profile MangoHud config".
    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if let Some(record) = self.draft().cloned() {
            self.edit(MangoHudRecord { enabled, ..record }, cx);
            self.forget_other_typing();
        }
    }

    /// An edit forgets the FPS text typed into another draft.
    fn forget_other_typing(&mut self) {
        let draft = self.draft().cloned();
        self.extra.typed_fps.retain_current(draft.as_ref());
    }

    /// A displayed-stat checkbox.
    pub fn set_stat(&mut self, stat: MangoHudStat, on: bool, cx: &mut Context<Self>) {
        self.edit_body(|record| record.with_stat(stat, on), cx);
    }

    /// Whether "Displayed Stats" is open for `record`: Classic's
    /// `defaultOpen` (any stat shown), read once per profile, then the
    /// user's toggles.
    pub(crate) fn stats_open(&mut self, record: &MangoHudRecord) -> bool {
        let any = MangoHudStat::ALL
            .into_iter()
            .any(|stat| record.stats.get(stat));
        self.extra.stats_section.latched(any)
    }

    /// The user toggled "Displayed Stats".
    pub fn set_stats_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.extra.stats_section.set(open);
        cx.notify();
    }

    /// The preset select: "Custom" (`""`) changes nothing, a preset applies.
    pub fn choose_preset(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(preset) = self.extra.presets.iter().find(|p| p.id == id).cloned() else {
            return;
        };
        self.edit_body(|record| record.with_preset(&preset), cx);
    }

    /// The position select.
    pub fn choose_position(&mut self, position: Option<MangoHudPosition>, cx: &mut Context<Self>) {
        self.edit_body(
            |record| MangoHudRecord {
                position,
                ..record.clone()
            },
            cx,
        );
    }

    /// The user typed `text` into the FPS limit: a whole number (or nothing)
    /// is saved, anything else shows the field error and saves nothing.
    pub fn set_fps_text(&mut self, text: String, cx: &mut Context<Self>) {
        if !self.body_editable() {
            return;
        }
        let parsed = parse_fps_limit(&text);
        if let Ok(limit) = parsed {
            self.edit_body(
                |record| MangoHudRecord {
                    fps_limit: limit,
                    ..record.clone()
                },
                cx,
            );
        }
        let draft = self.draft().cloned();
        self.extra.typed_fps.typed((), text, parsed.err(), draft);
        cx.notify();
    }

    /// The FPS limit field's text and error: the typed text while the draft
    /// is still what it was after the typing, else the draft's limit.
    pub fn fps_field(&self) -> (String, Option<&'static str>) {
        let draft = self.draft();
        self.extra.typed_fps.field((), draft, || {
            fps_text(draft.and_then(|record| record.fps_limit))
        })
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

    /// A select's state, created on first draw (`position` picks which).
    pub(crate) fn select_state(
        &mut self,
        position: bool,
        cx: &mut Context<Self>,
    ) -> Entity<SelectState> {
        let slot = if position {
            &mut self.extra.position_select
        } else {
            &mut self.extra.preset_select
        };
        slot.get_or_insert_with(|| cx.new(|_| SelectState::new()))
            .clone()
    }

    /// The FPS limit input, created on first draw.
    pub(crate) fn fps_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextInputState> {
        if let Some(input) = &self.extra.fps_input {
            return input.clone();
        }
        let input = cx.new(|cx| TextInputState::new(window, cx));
        self.extra.fps_input = Some(input.clone());
        input
    }
}
