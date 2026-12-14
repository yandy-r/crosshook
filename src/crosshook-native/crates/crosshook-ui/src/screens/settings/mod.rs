//! The Settings page (M3-06): a section list (left at desk widths, top
//! segmented at deck width) with the selected section's pane, saved
//! through the bridge's typed partial updates.
//!
//! Parity oracle: Classic `SettingsPage.tsx`, `SettingsPanel.tsx` and
//! `components/settings/*`. State lives in [`SettingsPageModel`];
//! this module draws it and turns input into intents. The framework is
//! the reusable part later issues plug into: a section is one
//! [`SettingsSection`] entry, one `*_section` builder and its patch
//! fields. Storage Health and Diagnostic Export (M3-09) own their
//! view-models ([`PrefixStorageModel`], [`DiagnosticsModel`]) next to the
//! page model, and Manage Launchers (M4-08) owns [`LaunchersModel`].
//! Appearance/accessibility changes apply live through
//! the theme; renderer and profiles-directory changes show the restart
//! banner. The SteamGridDB key only ever travels as a [`Secret`].

mod accessibility;
mod advanced;
mod appearance;
mod controls;
mod diagnostics;
mod general;
mod launchers;
mod layout;
mod prefix_deps;
mod prefix_storage;
mod profiles;
mod proton_defaults;
mod runner;
mod steamgriddb;

use crosshook_view_model::settings::ControllerChoice;

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use crosshook_view_model::settings::diagnostics::DiagnosticsModel;
use crosshook_view_model::settings::launchers::{LaunchersIntent, LaunchersModel};
use crosshook_view_model::settings::prefix_storage::PrefixStorageModel;
use crosshook_view_model::settings::runtime_services::RuntimeServices;
use crosshook_view_model::settings::{PageEffect, PageIntent, SettingsPageModel, SettingsSection};
use crosshook_widgets::form::{SecretInputState, SelectState, TextInputState};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::overlay::Overlays;
use crosshook_widgets::r#virtual::{Layout, VirtualListState};
use crosshook_widgets::theme::Theme;
use gpui::{App, AppContext as _, Context, Entity, ScrollHandle, Task, Window};

use crate::bridge::{dispatch_observed, EffectRunner, LocalFuture};
use crate::format::FormatLocale;
use crate::platform::clipboard::Clipboard;
use crate::platform::dialogs::FileDialogs;
use crate::platform::links::{ExternalLinks, LinkOpenError};
use crate::screens::nag_board::NagBoard;

/// Section navigation callback (the shell records it in history).
pub type SectionFn = Rc<dyn Fn(SettingsSection, &mut Window, &mut App)>;
/// Opens the onboarding wizard in create mode (Run setup wizard).
pub type SetupWizardFn = Rc<dyn Fn(&mut Window, &mut App)>;
/// Restart-now callback (the bridge shuts down and re-execs).
pub type RestartFn = Rc<dyn Fn(&mut App)>;
/// Live appearance callback: raw choices and scale.
/// The bridge records them on the session (so the portal listener
/// resolves the same state) and applies the theme.
pub type AppearanceFn = Rc<
    dyn Fn(
        crosshook_view_model::settings::ContrastChoice,
        crosshook_view_model::settings::MotionChoice,
        crosshook_view_model::settings::DensityChoice,
        f32,
        ControllerChoice,
        &mut App,
    ),
>;

/// Opens the folder holding an exported file (OpenURI portal).
pub type OpenFolderFn = Rc<dyn Fn(PathBuf, &mut App) -> LocalFuture<Result<(), LinkOpenError>>>;

/// What the Diagnostic Export section needs: the export runner, Open
/// folder and the clipboard (the save dialog uses the page's `dialogs`).
#[derive(Clone)]
pub struct DiagnosticsHost {
    /// Runs the export (the other effects are the screen's).
    pub runner: Rc<dyn EffectRunner<DiagnosticsModel>>,
    /// Shows the folder holding the archive.
    pub open_folder: OpenFolderFn,
    /// Copy path.
    pub clipboard: Rc<dyn Clipboard>,
}

/// What the Settings page needs from outside the view.
#[derive(Clone)]
pub struct SettingsHost {
    /// Runs the view-model's effects (load, saves, key, recent, reset).
    pub runner: Rc<dyn EffectRunner<SettingsPageModel>>,
    /// App runtime and event source for Advanced Settings.
    pub runtime_services: Option<crate::bridge::Session>,
    /// Portal file/directory pickers (M1-22, no gtk3).
    pub dialogs: Rc<dyn FileDialogs>,
    /// Allow-listed OpenURI links.
    pub links: Rc<dyn ExternalLinks>,
    /// Records a section selection in shell history. Filled by the shell.
    pub on_section: Option<SectionFn>,
    /// Opens the setup wizard from General. Filled by the shell; without it the row is not
    /// drawn.
    pub setup_wizard: Option<SetupWizardFn>,
    /// Restarts the app.
    pub restart: Option<RestartFn>,
    /// Applies live appearance choices through the session.
    pub on_appearance: Option<AppearanceFn>,
    /// Whether controller `auto` is active on this host (Deck/gamescope),
    /// for live resolution before the next start.
    /// Prefix storage scan, cleanup and history; `None` shows the
    /// section as unavailable.
    pub storage: Option<Rc<dyn EffectRunner<PrefixStorageModel>>>,
    /// Diagnostic export; `None` shows the section as unavailable.
    pub diagnostics: Option<DiagnosticsHost>,
    /// Manage Launchers list, re-export and delete; `None` shows the
    /// section as unavailable.
    pub launchers: Option<Rc<dyn EffectRunner<LaunchersModel>>>,
}

/// Focus id of a section's nav entry.
pub fn nav_focus_id(section: SettingsSection) -> String {
    format!("settings.nav.{}", section.id())
}

#[cfg(test)]
/// Default focus of the Settings route (its first nav entry).
pub const DEFAULT_FOCUS: &str = "settings.nav.general";

/// Icon of a section in the nav list (native icon set).
pub fn section_icon(section: SettingsSection) -> Icon {
    match section {
        SettingsSection::General => Icon::Settings,
        SettingsSection::Runner => Icon::Play,
        SettingsSection::ProtonDefaults => Icon::HardDriveDownload,
        SettingsSection::Appearance => Icon::LayoutGrid,
        SettingsSection::Accessibility => Icon::User,
        SettingsSection::PrefixDeps => Icon::Wrench,
        SettingsSection::Profiles => Icon::List,
        SettingsSection::SteamGridDb => Icon::Globe,
        SettingsSection::Advanced => Icon::Terminal,
        SettingsSection::ManageLaunchers => Icon::ExternalLink,
        SettingsSection::StorageHealth => Icon::HeartPulse,
        SettingsSection::DiagnosticExport => Icon::Download,
    }
}

/// The Settings page's state: the view-model, the input states and the
/// host links. Created by the shell when its host is given.
pub struct SettingsScreen {
    vm: SettingsPageModel,
    runner: Rc<dyn EffectRunner<SettingsPageModel>>,
    runtime_services: RuntimeServices,
    runtime_session: Option<crate::bridge::Session>,
    runtime_events: Option<Task<()>>,
    dialogs: Rc<dyn FileDialogs>,
    links: Rc<dyn ExternalLinks>,
    overlays: Overlays,
    on_section: Option<SectionFn>,
    setup_wizard: Option<SetupWizardFn>,
    restart: Option<RestartFn>,
    on_appearance: Option<AppearanceFn>,
    texts: HashMap<&'static str, Entity<TextInputState>>,
    selects: HashMap<&'static str, Entity<SelectState>>,
    secret: Entity<SecretInputState>,
    scroll: ScrollHandle,
    started: bool,
    /// Live controller preference once the user changes it this session.
    controller_choice: Option<ControllerChoice>,
    storage_vm: PrefixStorageModel,
    storage: Option<Rc<dyn EffectRunner<PrefixStorageModel>>>,
    /// The cleanup confirmation already opened (by `seq`), so each opens once.
    storage_confirm_shown: u64,
    diagnostics_vm: DiagnosticsModel,
    diagnostics: Option<DiagnosticsHost>,
    launchers_vm: LaunchersModel,
    /// The previous row order, used if a focused Delete button disappears.
    launcher_row_order: Vec<String>,
    launchers: Option<Rc<dyn EffectRunner<LaunchersModel>>>,
    /// The delete confirmation and the notice already shown (by `seq`).
    launchers_confirm_shown: u64,
    launchers_notice_shown: u64,
    /// The save-dialog flow; dropping it abandons the flow.
    export_pick: Option<Task<()>>,
    /// The scanned-prefix list's scroll and cursor.
    storage_rows: VirtualListState,
    /// Date and size formatting.
    locale: FormatLocale,
    /// The shell's nag board (YAN-904), given by the shell with
    /// [`Self::with_nags`]: General's "Dismissed tips" block resets through it.
    /// `None` (hostless tests) leaves that block out.
    nags: Option<Entity<NagBoard>>,
}

impl SettingsScreen {
    /// Creates the screen; call [`Self::start`] once it is attached.
    pub fn new(
        host: SettingsHost,
        overlays: Overlays,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut texts = HashMap::new();
        for id in TEXT_IDS {
            texts.insert(*id, cx.new(|cx| TextInputState::new(window, cx)));
        }
        let mut selects = HashMap::new();
        for id in SELECT_IDS {
            selects.insert(*id, cx.new(|_| SelectState::new()));
        }
        Self {
            vm: SettingsPageModel::new(),
            runner: host.runner,
            runtime_services: RuntimeServices::default(),
            runtime_session: host.runtime_services,
            runtime_events: None,
            dialogs: host.dialogs,
            links: host.links,
            overlays,
            on_section: host.on_section,
            setup_wizard: host.setup_wizard,
            restart: host.restart,
            on_appearance: host.on_appearance,
            texts,
            selects,
            secret: cx.new(|cx| SecretInputState::new(window, cx)),
            scroll: ScrollHandle::new(),
            started: false,
            controller_choice: None,
            storage_vm: PrefixStorageModel::new(),
            storage: host.storage,
            storage_confirm_shown: 0,
            diagnostics_vm: DiagnosticsModel::new(),
            diagnostics: host.diagnostics,
            launchers_vm: LaunchersModel::new(),
            launcher_row_order: Vec::new(),
            launchers: host.launchers,
            launchers_confirm_shown: 0,
            launchers_notice_shown: 0,
            export_pick: None,
            storage_rows: VirtualListState::new(
                Layout::Rows {
                    height: gpui::px(prefix_storage::ROW_HEIGHT),
                },
                0,
            ),
            locale: FormatLocale::from_environment(),
            nags: None,
        }
    }

    /// Gives the page the shell's nag board (YAN-904): General's "Dismissed tips" block
    /// reads the registry and resets the dismissed tips through it. The page re-renders when
    /// the board changes, so the button's state follows the registry.
    pub fn with_nags(mut self, board: Entity<NagBoard>, cx: &mut Context<Self>) -> Self {
        cx.observe(&board, |_, _, cx| cx.notify()).detach();
        self.nags = Some(board);
        self
    }

    /// Loads the settings once (mount). Later calls are no-ops.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        if self.started {
            return;
        }
        self.started = true;
        self.run_load(cx);
    }

    fn run_load(&mut self, cx: &mut Context<Self>) {
        let runner = self.runner.clone();
        crate::bridge::call(cx, runner.run(PageEffect::Load), |view, answer, cx| {
            if let Some(intent) = answer {
                view.dispatch(intent, cx);
            }
        })
        .detach();
        // The runtime-only lists (Classic loads the Proton lists and the
        // detection when their sections mount).
        self.dispatch(PageIntent::LoadLive, cx);
    }

    /// Reduces `intent` and runs its effects, applying live theme and
    /// controller changes after every step.
    pub fn dispatch(&mut self, intent: PageIntent, cx: &mut Context<Self>) {
        let picks_controller = matches!(
            intent,
            PageIntent::Edit(crosshook_view_model::settings::SettingsEdit::Controller(_))
        );
        let runner = self.runner.clone();
        dispatch_observed(
            self,
            intent,
            |view: &mut SettingsScreen| &mut view.vm,
            SettingsScreen::apply_live,
            &runner,
            cx,
        );
        if picks_controller {
            self.controller_choice = Some(self.vm.draft().controller);
        }
    }

    /// The user's live controller choice, once picked this session.
    pub fn controller_choice(&self) -> Option<ControllerChoice> {
        self.controller_choice
    }

    /// Selects a section from the nav. With a shell, the selection is a
    /// history push and the shell's restore sets the section (so the
    /// departing entry keeps the old section); hostless, it applies at
    /// once.
    pub fn select_section(
        &mut self,
        section: SettingsSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.vm.section() == section {
            return;
        }
        if let Some(on_section) = &self.on_section {
            let callback = on_section.clone();
            window.defer(cx, move |window, cx| callback(section, window, cx));
        } else {
            self.restore_section(section, cx);
        }
    }

    /// Restores a section from shell history (back/forward): no new entry.
    pub fn restore_section(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        if self.vm.section() != section {
            self.dispatch(PageIntent::RestoreSection(section), cx);
        }
        match section {
            // The shell retains this screen across routes. Lookups during a
            // launch can change the cache without a profile event.
            SettingsSection::Advanced => self.reload_runtime_services(cx),
            // Exports from the profile editor can change the list while Settings is hidden.
            SettingsSection::ManageLaunchers => {
                self.launchers_send(LaunchersIntent::Open, cx);
            }
            _ => {}
        }
    }

    /// The section pane's scroll handle (the shell registers it with
    /// the focus layer so keyboard/D-pad moves reveal the control).
    pub fn scroll_handle(&self) -> ScrollHandle {
        self.scroll.clone()
    }

    /// The view-model (tests and the shell).
    pub fn view_model(&self) -> &SettingsPageModel {
        &self.vm
    }

    /// Applies scale/density/contrast/motion live and reports a resolved
    /// controller change to the shell. `Auto` contrast/motion keep the
    /// running values; the portal listener owns them.
    fn apply_live(&mut self, cx: &mut Context<Self>) {
        if let Some(on_appearance) = self.on_appearance.clone() {
            let draft = self.vm.draft().clone();
            let scale =
                crosshook_view_model::settings::page_model::parse_scale(&draft.ui_scale_text)
                    .map(|v| v as f32)
                    .unwrap_or(self.vm.snapshot().ui_scale as f32);
            on_appearance(
                draft.contrast,
                draft.motion,
                draft.density,
                scale,
                draft.controller,
                cx,
            );
            return;
        }
        let current = *Theme::global(cx).options();
        let draft = self.vm.draft().clone();
        let snapshot = self.vm.snapshot().clone();
        let scale = crosshook_view_model::settings::page_model::parse_scale(&draft.ui_scale_text)
            .map(|v| v as f32)
            .unwrap_or(snapshot.ui_scale as f32);
        let mut options = current;
        options.ui_scale = scale;
        options.density = match draft.density {
            crosshook_view_model::settings::DensityChoice::Compact => {
                crosshook_widgets::theme::Density::Compact
            }
            crosshook_view_model::settings::DensityChoice::Comfortable => {
                crosshook_widgets::theme::Density::Comfortable
            }
            crosshook_view_model::settings::DensityChoice::Spacious => {
                crosshook_widgets::theme::Density::Spacious
            }
        };
        match draft.contrast {
            crosshook_view_model::settings::ContrastChoice::On => {
                options.contrast = crosshook_widgets::theme::Contrast::High;
            }
            crosshook_view_model::settings::ContrastChoice::Off => {
                options.contrast = crosshook_widgets::theme::Contrast::Standard;
            }
            // Hostless fallback (tests): no portal snapshot exists, so
            // Auto resolves to the no-preference defaults. Production
            // delegates to the bridge, which uses the real portal value.
            crosshook_view_model::settings::ContrastChoice::Auto => {
                options.contrast = crosshook_widgets::theme::Contrast::Standard;
            }
        }
        match draft.motion {
            crosshook_view_model::settings::MotionChoice::Reduced => options.reduced_motion = true,
            crosshook_view_model::settings::MotionChoice::Full => options.reduced_motion = false,
            crosshook_view_model::settings::MotionChoice::Auto => options.reduced_motion = false,
        }
        // The same choice drives the shell's controller input and legend.
        options.controller_mode = self.resolved_controller(cx);
        if options != current {
            // Production installs the GPUI Kit theme at startup; headless
            // shell tests only carry the widgets theme.
            if cx.try_global::<gpui_component::Theme>().is_some() {
                crate::app::apply_theme(options, cx);
            } else {
                Theme::set_global(Theme::global(cx).with_options(options), cx);
            }
            cx.refresh_windows();
        }
    }

    /// Resolves the choice for the current session's layout.
    pub fn resolved_controller(&self, cx: &gpui::App) -> bool {
        match self.vm.draft().controller {
            ControllerChoice::On => true,
            ControllerChoice::Off => false,
            ControllerChoice::Auto => crate::input::gamepad::auto_engaged(cx),
        }
    }
}

/// Text input ids (one `TextInputState` each).
const TEXT_IDS: &[&str] = &[
    "settings.general.proton-path",
    "settings.general.preset-id",
    "settings.proton.binary-path",
    "settings.appearance.scale",
    "settings.appearance.recent-limit",
    "settings.prefix-deps.binary-path",
    "settings.profiles.directory",
    "settings.profiles.history-limit",
];

/// Select ids (one `SelectState` each).
const SELECT_IDS: &[&str] = &[
    "settings.general.launch-method",
    "settings.general.trainer-mode",
    "settings.runner.preference",
    "settings.proton.provider",
    "settings.proton.install-root",
    "settings.advanced.coverage-profile",
    "settings.appearance.density",
    "settings.appearance.renderer",
    "settings.appearance.log-filter",
    "settings.accessibility.contrast",
    "settings.accessibility.motion",
    "settings.accessibility.controller",
];

/// Focus id of General's "Reset dismissed tips" button (YAN-904).
pub use general::{RESET_TIPS_ID, RETRY_PROBE_ID};
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_a11y;
#[cfg(test)]
mod tests_frame_budget;
#[cfg(test)]
mod tests_launchers;
#[cfg(test)]
mod tests_live;
#[cfg(test)]
mod tests_sections;
#[cfg(test)]
mod tests_storage_export;
#[cfg(test)]
mod tests_traversal;

/// Builds the page content (nav + section pane) and registers its
/// controls with `focus`, in Tab order. The shell places it under the
/// route banner.
pub use layout::build;
