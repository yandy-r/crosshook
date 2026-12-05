//! The native Install & Run screen (YAN-901): three tabs over three pure
//! view-models — Install ([`InstallGameModel`]), Update ([`UpdateGameModel`])
//! and Run executable ([`RunExecutableModel`]) — selected by a
//! [`TabStrip`](crosshook_widgets::form::TabStrip) and remembered in the
//! shell's history.
//!
//! Each flow owns its gpui state here: text inputs, selects, the bounded
//! [`LogViewState`], and one event task per `run_id`. The production ports
//! are `bridge::AppInstall` (all three services, one window owner) and
//! `bridge::AppInstallReview`; tests inject fakes. Every subscription is
//! event-driven; nothing polls.

mod field_rows;
mod fields;
mod install_panel;
mod launch_rows;
mod lutris_modal;
mod lutris_page;
pub(crate) use lutris_page::status as lutris_status;
mod lutris_panel;
mod lutris_rows;
mod render;
mod render_install;
mod render_steps;
mod render_update;
mod review_modal;
mod run;
mod tabs;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_a11y;
#[cfg(test)]
mod tests_frame_budget;
#[cfg(test)]
mod tests_install;
#[cfg(test)]
mod tests_launch;
#[cfg(test)]
mod tests_lutris;
#[cfg(all(test, feature = "test-support"))]
mod tests_review_editor;
#[cfg(test)]
mod tests_steps;
#[cfg(test)]
mod tests_support;
#[cfg(test)]
mod tests_tabs;
#[cfg(test)]
mod tests_traversal;
#[cfg(test)]
mod tests_update;
mod update_panel;

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use crosshook_view_model::install::launch_draft::InstallLaunchIntent;
use crosshook_view_model::install::{
    InstallField, InstallGameModel, InstallIntent, InstallTab, RunExecutableModel, RunField,
    RunIntent, UpdateGameModel, UpdateIntent,
};
use crosshook_view_model::profile::editor::{ProtonInstallOption, ProtonInstalls};
use crosshook_view_model::ViewModel as _;
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{SelectState, TextInputState};
use crosshook_widgets::overlay::Overlays;
use crosshook_widgets::r#virtual::LogViewState;
use gpui::{AnyElement, App, AppContext as _, Context, Entity, ScrollHandle, Task, Window};

use crate::bridge::{
    call, FileChooser, InstallPort, InstallReviewPort, Keyed, LutrisImportPort, RunExecutablePort,
    UpdatePort,
};
use install_panel::InstallPanel;
use lutris_panel::LutrisPanel;
use update_panel::UpdatePanel;

/// Which flow's Proton select a discovery answer belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flow {
    Install,
    Update,
}

/// Prefix of every focus id on the page (the tab strip, the three forms,
/// their logs and actions); the page scroller reveals all of them.
pub const FOCUS_PREFIX: &str = "install.";
/// Focus id prefix of the Run EXE/MSI tab's controls (unchanged from PR 1).
pub const RUN_PREFIX: &str = "install.";
/// Focus id prefix of the Install tab's controls.
pub const INSTALL_PREFIX: &str = "install.game.";
/// Focus id prefix of the Update tab's controls.
pub const UPDATE_PREFIX: &str = "install.update.";
/// Focus id prefix of the tab strip.
pub const TABS_PREFIX: &str = "install.tabs";
/// Classic's preview debounce.
const PREVIEW_DELAY: Duration = Duration::from_millis(400);
/// Classic's default-prefix debounce (`useInstallGame`).
pub const PREFIX_DELAY: Duration = Duration::from_millis(250);

/// Reports a tab selection to the shell (a history push, so Back returns to
/// the previous tab).
pub type TabFn = Rc<dyn Fn(InstallTab, &mut Window, &mut App)>;
/// Reports a profile the review saved; the shell opens its page once the
/// Library lists it.
pub type SavedFn = Rc<dyn Fn(String, &mut App)>;

/// What the page needs from outside the view.
#[derive(Clone)]
pub struct InstallHost {
    /// Run-executable service calls.
    pub run: Rc<dyn RunExecutablePort>,
    /// Install service calls.
    pub install: Rc<dyn InstallPort>,
    /// Update service calls.
    pub update: Rc<dyn UpdatePort>,
    /// The review's save, through `ProfileWriter`.
    pub review: Rc<dyn InstallReviewPort>,
    /// The review's embedded profile editor (Classic `ProfileFormSections`);
    /// `None` shows only the name, final executable and candidates.
    pub review_editor: Option<crate::bridge::ReviewEditorFactory>,
    /// Lutris preview and supervised selected-batch imports.
    pub lutris: Option<Rc<dyn LutrisImportPort>>,
    /// Host-normalizing portal file and directory chooser.
    pub chooser: Rc<dyn FileChooser>,
    /// Clipboard used by the logs' explicit copy actions.
    pub clipboard: Rc<dyn crate::platform::clipboard::Clipboard>,
    /// Reports a tab selection to the shell; `None` (no shell) selects at once.
    pub on_tab: Option<TabFn>,
    /// Reports a saved review profile to the shell.
    pub on_saved: Option<SavedFn>,
}

/// The native Install & Run screen.
pub struct InstallScreen {
    tab: InstallTab,
    host: InstallHost,
    overlays: Overlays,
    scroll: ScrollHandle,
    /// The Install tab's state (the default tab, mounted with the screen).
    install: InstallPanel,
    /// The Update tab's state; its profile list loads when the tab first
    /// shows.
    update: UpdatePanel,
    /// The Lutris prepare/select/import modal and its one batch feed.
    lutris: LutrisPanel,
    // Run EXE/MSI (PR 1).
    model: RunExecutableModel,
    texts: HashMap<RunField, Entity<TextInputState>>,
    proton_select: Entity<SelectState>,
    log: LogViewState,
    runs: Keyed<String, Task<()>>,
    preview_task: Option<Task<()>>,
    detail_open: bool,
    copy_status: Option<String>,
}

impl InstallScreen {
    /// Builds the Install & Run screen on its Install tab: the install form
    /// discovers Proton, and so does the Run tab (kept as in PR 1).
    pub fn new(
        host: InstallHost,
        overlays: Overlays,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let texts = RunField::EDITABLE
            .into_iter()
            .map(|field| (field, cx.new(|cx| TextInputState::new(window, cx))))
            .collect();
        let install = InstallPanel::new(window, cx);
        let mut screen = Self {
            tab: InstallTab::default(),
            host,
            overlays,
            scroll: ScrollHandle::new(),
            install,
            update: UpdatePanel::new(window, cx),
            lutris: LutrisPanel::new(),
            model: RunExecutableModel::new(),
            texts,
            proton_select: cx.new(|_| SelectState::new()),
            log: LogViewState::default(),
            runs: Keyed::default(),
            preview_task: None,
            detail_open: false,
            copy_status: None,
        };
        screen.send(RunIntent::Mount, cx);
        screen.reload_proton(Flow::Install, cx);
        screen.send_launch(InstallLaunchIntent::Mount, cx);
        screen
    }

    /// The selected tab.
    pub fn tab(&self) -> InstallTab {
        self.tab
    }

    /// Selects a tab from the strip. With a shell, the selection is a
    /// history push and the shell's restore sets the tab (so the departing
    /// entry keeps the old tab); hostless, it applies at once.
    pub fn select_tab(&mut self, tab: InstallTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab == tab {
            return;
        }
        if let Some(on_tab) = self.host.on_tab.clone() {
            let callback = on_tab.clone();
            window.defer(cx, move |window, cx| callback(tab, window, cx));
        } else {
            self.restore_tab(tab, cx);
        }
    }

    /// Restores a tab from shell history (back/forward) or a fresh
    /// navigation: no new entry.
    pub fn restore_tab(&mut self, tab: InstallTab, cx: &mut Context<Self>) {
        if self.tab != tab {
            self.tab = tab;
        }
        if tab == InstallTab::Update {
            if self.update.mounted {
                // The retained screen outlives profile saves and failed
                // initial loads. Revisiting Update is an event-driven retry
                // and picks up newly installed profiles; no polling needed.
                self.send_update(UpdateIntent::ReloadProfiles, cx);
            } else {
                self.update.mounted = true;
                self.send_update(UpdateIntent::Mount, cx);
                self.reload_proton(Flow::Update, cx);
            }
        }
        cx.notify();
    }

    /// The page's scroller, for focus reveal.
    pub fn scroll_handle(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// The Run EXE/MSI view-model (tests and the renderer).
    pub fn model(&self) -> &RunExecutableModel {
        &self.model
    }

    /// The Install view-model.
    pub fn install_model(&self) -> &InstallGameModel {
        &self.install.model
    }

    /// The Update view-model.
    pub fn update_model(&self) -> &UpdateGameModel {
        &self.update.model
    }

    /// Opens or closes the preview's wrapper/environment details.
    pub fn toggle_detail(&mut self, cx: &mut Context<Self>) {
        if self.model.preview().is_some() {
            self.detail_open = !self.detail_open;
            cx.notify();
        }
    }

    /// Copies one preview environment group on an explicit activation.
    pub fn copy_group(&mut self, index: usize, cx: &mut Context<Self>) {
        use crate::screens::launch::pipeline::detail::{copied_status, DetailModel};

        let Some(preview) = self.model.preview() else {
            return;
        };
        let detail = DetailModel::new(preview);
        let Some(group) = detail.groups.get(index) else {
            return;
        };
        self.host.clipboard.write_text(&group.clipboard_text(), cx);
        self.copy_status = Some(copied_status(group));
        cx.notify();
    }

    /// Reduces `intent` and runs every effect in order.
    pub fn send(&mut self, intent: RunIntent, cx: &mut Context<Self>) {
        if matches!(
            intent,
            RunIntent::SetField { .. } | RunIntent::PreviewLoaded { .. } | RunIntent::Reset
        ) {
            self.copy_status = None;
        }
        let clear_run = matches!(intent, RunIntent::StartConfirmed | RunIntent::Reset);
        if clear_run {
            self.runs = Keyed::default();
            self.log = LogViewState::default();
        }
        if matches!(intent, RunIntent::Reset) {
            self.preview_task = None;
        }
        let effects = self.model.reduce(intent);
        if self.model.preview().is_none() {
            self.detail_open = false;
        }
        for effect in effects {
            self.run_effect(effect, cx);
        }
        cx.notify();
    }

    /// Reduces an Install intent and runs every effect in order.
    pub fn send_install(&mut self, intent: InstallIntent, cx: &mut Context<Self>) {
        let errors_before = self.install_field_errors();
        let clear_run = matches!(intent, InstallIntent::StartConfirmed | InstallIntent::Reset);
        if clear_run {
            self.install.runs = Keyed::default();
            self.install.log = LogViewState::default();
            self.install.generated = None;
            self.install.prefix_task = None;
        }
        if matches!(intent, InstallIntent::Reset) {
            self.install.prefix_task = None;
            // Classic's reset rebuilds the draft profile: the preset and
            // the environment table go with it.
            self.send_launch(InstallLaunchIntent::Reset, cx);
        }
        // A picker result reaches the review only when the pure model accepts
        // it (the latest request, a successful pick, and an editable form).
        let picked = match &intent {
            InstallIntent::PathPicked { field, .. }
                if matches!(
                    field,
                    InstallField::InstalledGameExecutablePath | InstallField::WorkingDirectory
                ) =>
            {
                Some((*field, self.install.model.field_text(*field).to_owned()))
            }
            _ => None,
        };
        // The page's final executable and the review modal edit the same
        // draft: a page edit reaches the retained review session too.
        self.sync_review_edits(&intent);
        let effects = self.install.model.reduce(intent);
        if let Some((field, previous)) = picked {
            let value = self.install.model.field_text(field).to_owned();
            if value != previous {
                self.sync_review_edits(&InstallIntent::SetField { field, value });
            }
        }
        self.reveal_new_field_error(&errors_before);
        for effect in effects {
            self.install_effect(effect, cx);
        }
        cx.notify();
    }

    /// Reduces an Update intent and runs every effect in order.
    pub fn send_update(&mut self, intent: UpdateIntent, cx: &mut Context<Self>) {
        if matches!(intent, UpdateIntent::StartConfirmed | UpdateIntent::Reset) {
            self.update.runs = Keyed::default();
            self.update.log = LogViewState::default();
        }
        let effects = self.update.model.reduce(intent);
        for effect in effects {
            self.update_effect(effect, cx);
        }
        cx.notify();
    }

    /// Mirrors a page-side edit of the final executable into the retained
    /// review session, so the modal and the page show one draft.
    fn sync_review_edits(&mut self, intent: &InstallIntent) {
        let update: Box<dyn FnOnce(&mut crosshook_view_model::install::InstallReview)> =
            match intent {
                InstallIntent::SetField {
                    field: InstallField::InstalledGameExecutablePath,
                    value,
                } => Box::new(move |draft| draft.set_executable_path(value.clone())),
                InstallIntent::SetField {
                    field: InstallField::WorkingDirectory,
                    value,
                } => Box::new(move |draft| draft.set_working_directory(value.clone())),
                InstallIntent::SelectCandidate { index } => Box::new(move |draft| {
                    draft.select_candidate(*index);
                }),
                _ => return,
            };
        if let Some(mut session) = self.install.review.session_mut() {
            session.edit_draft(update);
        }
    }

    fn proton_slot(&mut self, flow: Flow) -> &mut ProtonInstalls {
        match flow {
            Flow::Install => &mut self.install.proton,
            Flow::Update => &mut self.update.proton,
        }
    }

    fn proton_request_slot(&mut self, flow: Flow) -> &mut Option<u64> {
        match flow {
            Flow::Install => &mut self.install.proton_request,
            Flow::Update => &mut self.update.proton_request,
        }
    }

    /// Asks Proton discovery for `flow` again; only the newest answer applies.
    pub(crate) fn reload_proton(&mut self, flow: Flow, cx: &mut Context<Self>) {
        let Some(request) = self.next_proton_request(flow) else {
            return;
        };
        let list = match flow {
            Flow::Install => self.host.install.list_proton_installs(),
            Flow::Update => self.host.update.list_proton_installs(),
        };
        call(cx, list, move |screen, result, cx| {
            screen.proton_loaded(flow, request, result, cx);
        })
        .detach();
    }

    fn next_proton_request(&mut self, flow: Flow) -> Option<u64> {
        let request = self.proton_request_slot(flow);
        *request = Some(request.map_or(1, |previous| previous + 1));
        let request = *request;
        let state = self.proton_slot(flow);
        *state = match std::mem::take(state) {
            ProtonInstalls::Loaded(installs, labels)
            | ProtonInstalls::Loading(installs, labels) => {
                ProtonInstalls::Loading(installs, labels)
            }
            _ => ProtonInstalls::Loading(Vec::new(), Vec::new()),
        };
        request
    }

    fn proton_loaded(
        &mut self,
        flow: Flow,
        request: u64,
        result: Result<Vec<ProtonInstallOption>, ServiceError>,
        cx: &mut Context<Self>,
    ) {
        use crosshook_view_model::profile::editor::{proton_install_labels, sort_proton_installs};

        if *self.proton_request_slot(flow) != Some(request) {
            return;
        }
        *self.proton_request_slot(flow) = None;
        let state = self.proton_slot(flow);
        *state = match result {
            Ok(mut installs) => {
                sort_proton_installs(&mut installs);
                let labels = proton_install_labels(&installs);
                ProtonInstalls::Loaded(installs, labels)
            }
            Err(error) if error.kind == ServiceErrorKind::Cancelled => ProtonInstalls::Idle,
            Err(error) => ProtonInstalls::Failed(error.to_string()),
        };
        cx.notify();
    }

    /// Number of live job subscriptions across the three flows (tests).
    #[cfg(test)]
    fn run_task_count(&self) -> usize {
        self.runs.len() + self.install.runs.len() + self.update.runs.len()
    }
}

/// Builds the page content and registers its controls with `focus`.
pub fn build(
    screen: &gpui::Entity<InstallScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    render::build(screen, focus, window, cx)
}
