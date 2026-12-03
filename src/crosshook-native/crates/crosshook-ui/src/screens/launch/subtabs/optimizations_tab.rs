//! The Optimizations sub-tab: the launch optimization catalog's toggles,
//! autosaved through [`RecordTab`] as a `launch.optimizations` section save
//! (no health invalidation), and the presets: the bundled ones, the profile's
//! saved ones and "Save preset". The drawing is in [`view`].
//!
//! Parity oracle: React `OptimizationsTabContent.tsx`,
//! `LaunchOptimizationsPanel.tsx` and `useProfileLaunchAutosave.ts`
//! (`toggleLaunchOptimization`, `switchLaunchOptimizationPreset`,
//! `applyBundledOptimizationPreset`, `saveManualOptimizationPreset`).
//!
//! - **Catalog.** The catalog, the bundled presets and the host capabilities
//!   (the cached readiness snapshot, never probed on render) load once, on
//!   the first profile. Rows are drawn only once the catalog and the
//!   profile's record are loaded; a catalog that fails shows its error and a
//!   Retry, never an empty form.
//! - **Toggles** that conflict with an enabled option are refused with
//!   Classic's warning chip; any other toggle edits the draft on the same
//!   frame (core's mirroring into the active preset included).
//! - **Presets.** Choosing a preset that would replace enabled toggles not
//!   held by a preset asks first (the overlay confirm, or an inline choice
//!   without overlays). Every preset action waits for the toggles' writes to
//!   settle, then runs the preset service and adopts the re-read section.

mod presets;
mod view;

pub(super) use view::build;

use std::rc::Rc;

use crosshook_view_model::launch::options::{
    BundledPreset, CapabilityStatus, OptimizationCatalog, OptimizationSection, OptimizationsRecord,
    PresetChoice,
};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::{AutosaveSection, AutosaveStatus, RevisionHash};
use crosshook_view_model::ServiceError;
use crosshook_widgets::form::{SelectState, TextInputState};
use crosshook_widgets::overlay::Overlays;
use gpui::{AppContext as _, Context, Entity, Window};

use super::record_tab::{RecordSpec, RecordTab};
use crate::bridge::{
    call, optimizations_revision, LaunchOptionsPort, LocalFuture, OptimizationsLoad,
    OptimizationsSaveJob, OptimizationsSaveOutcome, ProfileBase,
};

/// The Optimizations section of [`RecordTab`].
pub struct OptimizationsSpec;

impl RecordSpec for OptimizationsSpec {
    type Record = OptimizationsRecord;
    type Extra = OptimizationsExtra;
    const SECTION: AutosaveSection = AutosaveSection::LaunchOptimizations;
    const NOUN: &'static str = "optimizations";

    fn load(
        port: &dyn LaunchOptionsPort,
        name: String,
    ) -> LocalFuture<Result<OptimizationsLoad, ServiceError>> {
        port.load_optimizations(name)
    }

    fn save(
        port: &dyn LaunchOptionsPort,
        job: OptimizationsSaveJob,
    ) -> LocalFuture<OptimizationsSaveOutcome> {
        port.save_optimizations(job)
    }

    fn revision(base: &ProfileBase, record: &OptimizationsRecord) -> RevisionHash {
        optimizations_revision(base, record)
    }
}

/// The Optimizations sub-tab of one profile.
pub type OptimizationsTab = RecordTab<OptimizationsSpec>;

/// What only the Optimizations tab keeps.
pub struct OptimizationsExtra {
    /// Shared with the view, which draws from it without a per-frame copy.
    catalog: Option<Rc<OptimizationCatalog>>,
    catalog_loading: bool,
    catalog_error: Option<String>,
    bundled: Rc<[BundledPreset]>,
    capabilities: Rc<[CapabilityStatus]>,
    /// The bundled presets and capabilities were asked for.
    lists_requested: bool,
    /// The detail-level tab shown.
    section: OptimizationSection,
    overlays: Option<Overlays>,
    /// A preset choice waiting for the inline confirmation (no overlays).
    confirm: Option<PresetChoice>,
    /// A preset action is running.
    busy: bool,
    preset_select: Option<Entity<SelectState>>,
    manual_input: Option<Entity<TextInputState>>,
    /// The "Save preset" name as typed.
    manual_name: String,
}

impl OptimizationsTab {
    /// An idle tab over `port`; the catalog loads on the first profile.
    pub fn new(
        port: Rc<dyn LaunchOptionsPort>,
        overlays: Option<Overlays>,
        cx: &mut Context<Self>,
    ) -> Self {
        let extra = OptimizationsExtra {
            catalog: None,
            catalog_loading: false,
            catalog_error: None,
            bundled: Rc::from(Vec::new()),
            capabilities: Rc::from(Vec::new()),
            lists_requested: false,
            section: OptimizationSection::Recommended,
            overlays,
            confirm: None,
            busy: false,
            preset_select: None,
            manual_input: None,
            manual_name: String::new(),
        };
        Self::with_extra(port, extra, cx)
    }

    /// Shows `profile` (see [`RecordTab::sync_profile`]), loading the catalog
    /// and the preset lists on the first one.
    pub fn sync(&mut self, profile: Option<(String, LaunchMethod)>, cx: &mut Context<Self>) {
        if profile.is_some() {
            self.ensure_catalog(cx);
            self.ensure_lists(cx);
        }
        if profile.as_ref().map(|(name, _)| name.trim()) != self.profile() {
            self.extra.confirm = None;
        }
        self.sync_profile(profile, cx);
    }

    /// The catalog, once loaded.
    pub fn catalog(&self) -> Option<&OptimizationCatalog> {
        self.extra.catalog.as_deref()
    }

    /// The catalog's load error, if it failed.
    pub fn catalog_error(&self) -> Option<&str> {
        self.extra.catalog_error.as_deref()
    }

    /// The enabled ids the controls show.
    pub fn enabled(&self) -> &[String] {
        self.draft()
            .map_or(&[], |record| record.enabled_option_ids.as_slice())
    }

    /// The enabled ids for the Steam Options preview: the draft, unless a
    /// switch waits. `None` before the first load.
    pub fn current_ids(&self) -> Option<Vec<String>> {
        self.switching()
            .is_none()
            .then(|| self.draft().map(|record| record.enabled_option_ids.clone()))
            .flatten()
    }

    /// The bundled presets.
    pub fn bundled(&self) -> &[BundledPreset] {
        &self.extra.bundled
    }

    /// The detail-level tab shown.
    pub fn section(&self) -> OptimizationSection {
        self.extra.section
    }

    /// The preset choice waiting for the inline confirmation.
    pub fn pending_confirm(&self) -> Option<&PresetChoice> {
        self.extra.confirm.as_ref()
    }

    /// Whether a preset action is running.
    pub fn busy(&self) -> bool {
        self.extra.busy
    }

    fn ensure_catalog(&mut self, cx: &mut Context<Self>) {
        if self.extra.catalog.is_some() || self.extra.catalog_loading {
            return;
        }
        self.extra.catalog_loading = true;
        self.extra.catalog_error = None;
        call(
            cx,
            self.port.optimization_catalog(),
            |tab: &mut Self, result, cx| {
                tab.extra.catalog_loading = false;
                match result {
                    Ok(entries) => {
                        tab.extra.catalog = Some(Rc::new(OptimizationCatalog::new(entries)));
                        tab.extra.catalog_error = None;
                    }
                    Err(error) => tab.extra.catalog_error = Some(error.message),
                }
                cx.notify();
            },
        )
        .detach();
        cx.notify();
    }

    /// The catalog error's Retry.
    pub fn retry_catalog(&mut self, cx: &mut Context<Self>) {
        self.ensure_catalog(cx);
    }

    /// The bundled presets and the capabilities: a failure leaves the list
    /// empty (no built-in presets, no capability hints), as Classic's does.
    fn ensure_lists(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.extra.lists_requested, true) {
            return;
        }
        call(
            cx,
            self.port.bundled_optimization_presets(),
            |tab: &mut Self, result, cx| {
                tab.extra.bundled = Rc::from(result.unwrap_or_default());
                cx.notify();
            },
        )
        .detach();
        call(
            cx,
            self.port.capabilities(),
            |tab: &mut Self, result, cx| {
                tab.extra.capabilities = Rc::from(result.unwrap_or_default());
                cx.notify();
            },
        )
        .detach();
    }

    /// The user set option `id` to `next`.
    pub fn toggle(&mut self, id: &str, next: bool, cx: &mut Context<Self>) {
        let (Some(catalog), Some(draft)) = (self.extra.catalog.clone(), self.draft().cloned())
        else {
            return;
        };
        if self.extra.busy {
            return;
        }
        match catalog.toggle(&draft.enabled_option_ids, id, next) {
            Ok(ids) => self.edit(draft.with_enabled(ids), cx),
            Err(blocked) => self.set_notice(
                AutosaveStatus::warning(blocked.label, Some(blocked.detail)),
                cx,
            ),
        }
    }

    /// The user chose a detail-level tab.
    pub fn select_section(&mut self, section: OptimizationSection, cx: &mut Context<Self>) {
        self.extra.section = section;
        cx.notify();
    }

    /// The preset select's state, created on first draw.
    pub(crate) fn preset_select(&mut self, cx: &mut Context<Self>) -> Entity<SelectState> {
        self.extra
            .preset_select
            .get_or_insert_with(|| cx.new(|_| SelectState::new()))
            .clone()
    }

    /// The "Save preset" name input, created on first draw.
    pub(crate) fn manual_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextInputState> {
        if let Some(input) = &self.extra.manual_input {
            return input.clone();
        }
        let input = cx.new(|cx| TextInputState::new(window, cx));
        self.extra.manual_input = Some(input.clone());
        input
    }

    /// The view's shared lists: catalog, bundled presets and capabilities.
    pub(crate) fn lists(
        &self,
    ) -> (
        Option<Rc<OptimizationCatalog>>,
        Rc<[BundledPreset]>,
        Rc<[CapabilityStatus]>,
    ) {
        (
            self.extra.catalog.clone(),
            self.extra.bundled.clone(),
            self.extra.capabilities.clone(),
        )
    }

    /// The "Save preset" name as typed.
    pub fn manual_name(&self) -> &str {
        &self.extra.manual_name
    }

    /// The user typed into the "Save preset" name.
    pub fn set_manual_name(&mut self, value: String, cx: &mut Context<Self>) {
        self.extra.manual_name = value;
        cx.notify();
    }
}
