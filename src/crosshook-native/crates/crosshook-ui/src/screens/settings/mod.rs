//! The Settings page (M3-06): a section list (left at desk widths, top
//! segmented at deck width) with the selected section's pane, saved
//! through the bridge's typed partial updates.
//!
//! Parity oracle: Classic `SettingsPage.tsx`, `SettingsPanel.tsx` and
//! `components/settings/*`. State lives in [`SettingsPageModel`];
//! this module draws it and turns input into intents. The framework is
//! the reusable part later issues plug into: a section is one
//! [`SettingsSection`] entry, one `*_section` builder and its patch
//! fields. M3-09 (storage health, diagnostic export), M3-10 (Advanced
//! content) and M4-08 (manage launchers) slots render as unwired
//! placeholders. Appearance/accessibility changes apply live through
//! the theme; renderer and profiles-directory changes show the restart
//! banner. The SteamGridDB key only ever travels as a [`Secret`].

mod accessibility;
mod advanced;
mod appearance;
mod controls;
mod general;
mod placeholders;
mod prefix_deps;
mod profiles;
mod proton_defaults;
mod runner;
mod steamgriddb;

use std::collections::HashMap;
use std::rc::Rc;

use crosshook_view_model::settings::{
    PageEffect, PageIntent, SectionSave, SettingsPageModel, SettingsSection,
};
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::{SecretInputState, SelectState, TextInputState};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::overlay::Overlays;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, AppContext as _, Context, Entity,
    InteractiveElement as _, IntoElement as _, ParentElement as _, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use crate::bridge::{dispatch_observed, EffectRunner};
use crate::platform::dialogs::FileDialogs;
use crate::platform::links::ExternalLinks;

/// Section navigation callback (the shell records it in history).
pub type SectionFn = Rc<dyn Fn(SettingsSection, &mut Window, &mut App)>;
/// Restart-now callback (the bridge shuts down and re-execs).
pub type RestartFn = Rc<dyn Fn(&mut App)>;
/// Live appearance callback: raw choices + scale + resolved controller.
/// The bridge records them on the session (so the portal listener
/// resolves the same state) and applies the theme.
pub type AppearanceFn = Rc<
    dyn Fn(
        crosshook_view_model::settings::ContrastChoice,
        crosshook_view_model::settings::MotionChoice,
        crosshook_view_model::settings::DensityChoice,
        f32,
        bool,
        &mut App,
    ),
>;

/// What the Settings page needs from outside the view.
#[derive(Clone)]
pub struct SettingsHost {
    /// Runs the view-model's effects (load, saves, key, recent, reset).
    pub runner: Rc<dyn EffectRunner<SettingsPageModel>>,
    /// Portal file/directory pickers (M1-22, no gtk3).
    pub dialogs: Rc<dyn FileDialogs>,
    /// Allow-listed OpenURI links.
    pub links: Rc<dyn ExternalLinks>,
    /// Records a section selection in shell history. Filled by the shell.
    pub on_section: Option<SectionFn>,
    /// Restarts the app.
    pub restart: Option<RestartFn>,
    /// Applies live appearance choices through the session.
    pub on_appearance: Option<AppearanceFn>,
    /// Whether controller `auto` is active on this host (Deck/gamescope),
    /// for live resolution before the next start.
    pub controller_auto_active: bool,
}

/// Focus id of a section's nav entry.
pub fn nav_focus_id(section: SettingsSection) -> String {
    format!("settings.nav.{}", section.id())
}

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
    dialogs: Rc<dyn FileDialogs>,
    links: Rc<dyn ExternalLinks>,
    overlays: Overlays,
    on_section: Option<SectionFn>,
    restart: Option<RestartFn>,
    on_appearance: Option<AppearanceFn>,
    controller_auto_active: bool,
    texts: HashMap<&'static str, Entity<TextInputState>>,
    selects: HashMap<&'static str, Entity<SelectState>>,
    secret: Entity<SecretInputState>,
    scroll: ScrollHandle,
    started: bool,
    /// Resolved controller mode once the user picks one this session;
    /// `None` leaves the startup reader untouched.
    controller_choice: Option<bool>,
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
            dialogs: host.dialogs,
            links: host.links,
            overlays,
            on_section: host.on_section,
            restart: host.restart,
            on_appearance: host.on_appearance,
            controller_auto_active: host.controller_auto_active,
            texts,
            selects,
            secret: cx.new(|cx| SecretInputState::new(window, cx)),
            scroll: ScrollHandle::new(),
            started: false,
            controller_choice: None,
        }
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
            self.controller_choice = Some(self.resolved_controller());
        }
    }

    /// The user's live controller choice, once picked this session.
    pub fn controller_choice(&self) -> Option<bool> {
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
            self.dispatch(PageIntent::SelectSection(section), cx);
        }
    }

    /// Restores a section from shell history (back/forward): no new entry.
    pub fn restore_section(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        if self.vm.section() != section {
            self.dispatch(PageIntent::RestoreSection(section), cx);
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
            let resolved = self.resolved_controller();
            on_appearance(
                draft.contrast,
                draft.motion,
                draft.density,
                scale,
                resolved,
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
        // Controller flag follows the resolved mode; the shell starts
        // or stops the reader when it changes (see `resolved_controller`).
        options.controller_mode = self.resolved_controller();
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

    /// Controller mode resolved against this host: explicit `on`/`off`
    /// win; `auto` follows Deck/gamescope detection. The shell compares
    /// it with the running reader and starts/stops it live.
    pub fn resolved_controller(&self) -> bool {
        match self.vm.draft().controller {
            crosshook_view_model::settings::ControllerChoice::On => true,
            crosshook_view_model::settings::ControllerChoice::Off => false,
            crosshook_view_model::settings::ControllerChoice::Auto => self.controller_auto_active,
        }
    }
}

/// Text input ids (one `TextInputState` each).
const TEXT_IDS: &[&str] = &[
    "settings.general.proton-path",
    "settings.general.preset-id",
    "settings.proton.provider",
    "settings.proton.install-root",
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
    "settings.appearance.density",
    "settings.appearance.renderer",
    "settings.appearance.log-filter",
    "settings.accessibility.contrast",
    "settings.accessibility.motion",
    "settings.accessibility.controller",
];

/// Builds the page content (nav + section pane) and registers its
/// controls with `focus`, in Tab order. The shell places it under the
/// route banner.
pub fn build(
    screen: &Entity<SettingsScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let viewport_w = f32::from(window.viewport_size().width);
    let section = screen.read(cx).vm.section();
    let nav = nav_build(screen, &theme, section, viewport_w, focus, window, cx);
    let content = section_build(screen, &theme, focus, window, cx);
    // Deck width: nav on top; desk: nav on the left (YAN-853 shell).
    if viewport_w < 1100.0 {
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(theme.spacing(12.0))
            .child(nav)
            .child(div().flex_1().min_h_0().child(content))
            .into_any_element()
    } else {
        div()
            .size_full()
            .flex()
            .gap(theme.spacing(16.0))
            .child(nav)
            .child(div().flex_1().min_w_0().child(content))
            .into_any_element()
    }
}

fn nav_build(
    screen: &Entity<SettingsScreen>,
    theme: &Theme,
    section: SettingsSection,
    viewport_w: f32,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let wide = viewport_w >= 1100.0;
    let mut list = div().flex().gap(theme.spacing(4.0));
    list = if wide {
        list.flex_col().w(theme.spacing(200.0)).flex_none()
    } else {
        list.flex_row().flex_wrap()
    };
    for entry in SettingsSection::ALL {
        let selected = *entry == section;
        let id = nav_focus_id(*entry);
        let face = div()
            .flex()
            .items_center()
            .gap(theme.spacing(8.0))
            .when(selected, |face| face.bg(theme.color(ColorToken::Surface)))
            .child(styles::icon(
                theme,
                section_icon(*entry),
                IconSize::Sm,
                if selected {
                    ColorToken::Accent
                } else {
                    ColorToken::TextSubtle
                },
            ))
            .child(entry.title());
        let target = screen.downgrade();
        let entry = *entry;
        let item = Focusable::new(
            FocusId::from(id),
            Zone::Content,
            A11y::new(Role::Button, entry.title()).selected(selected),
            face,
        )
        .on_activate(move |window, cx| {
            target
                .update(cx, |view, cx| view.select_section(entry, window, cx))
                .ok();
        })
        .build(focus, window, cx);
        list = list.child(item);
    }
    list.into_any_element()
}

fn section_build(
    screen: &Entity<SettingsScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    screen.update(cx, |view, cx| {
        view.start(cx);
        let section = view.vm.section();
        let mut col = div().flex().flex_col().gap(theme.spacing(12.0));
        if let Some(error) = view.vm.load_error().map(ToOwned::to_owned) {
            col = col.child(banner(
                theme,
                Icon::TriangleAlert,
                format!("Settings could not be loaded: {error}. Showing defaults; the file was not changed."),
            ));
        }
        if view.vm.restart_needed() {
            let restart = view.restart.clone();
            col = col.child(restart_banner(theme, view, restart, focus, window, cx));
        }
        if let Some(notice) = view.vm.notice().map(ToOwned::to_owned) {
            col = col.child(banner(theme, Icon::Info, notice));
        }
        let body = match section {
            SettingsSection::General => view.general_section(theme, focus, window, cx),
            SettingsSection::Runner => view.runner_section(theme, focus, window, cx),
            SettingsSection::ProtonDefaults => {
                view.proton_defaults_section(theme, focus, window, cx)
            }
            SettingsSection::Appearance => view.appearance_section(theme, focus, window, cx),
            SettingsSection::Accessibility => {
                view.accessibility_section(theme, focus, window, cx)
            }
            SettingsSection::PrefixDeps => view.prefix_deps_section(theme, focus, window, cx),
            SettingsSection::Profiles => view.profiles_section(theme, focus, window, cx),
            SettingsSection::SteamGridDb => view.steamgriddb_section(theme, focus, window, cx),
            SettingsSection::Advanced => view.advanced_section(theme, focus, window, cx),
            SettingsSection::ManageLaunchers
            | SettingsSection::StorageHealth
            | SettingsSection::DiagnosticExport => {
                view.placeholder_section(theme, section)
            }
        };
        col = col.child(body);
        let scroll = view.scroll.clone();
        div()
            .id("settings.scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(col)
            .into_any_element()
    })
}

fn banner(theme: &Theme, icon: Icon, text: String) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(styles::icon(theme, icon, IconSize::Sm, ColorToken::Warning))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .flex_1()
                .child(SharedString::from(text)),
        )
        .into_any_element()
}

fn restart_banner(
    theme: &Theme,
    view: &SettingsScreen,
    restart: Option<RestartFn>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut Context<SettingsScreen>,
) -> AnyElement {
    let override_note = if view.vm.snapshot().renderer.source.overrides_settings() {
        " A renderer override (flag or CROSSHOOK_RENDERER) is active and wins over the saved value."
    } else {
        ""
    };
    let text =
        format!("Restart CrossHook to apply the renderer or profiles directory.{override_note}");
    let mut row = div()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(styles::icon(
            theme,
            Icon::TriangleAlert,
            IconSize::Sm,
            ColorToken::Warning,
        ))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .flex_1()
                .child(SharedString::from(text)),
        );
    if let Some(restart) = restart {
        let face = styles::button(theme, ButtonVariant::Primary, ButtonSize::Compact)
            .apply(div().flex().items_center().justify_center())
            .child("Restart now");
        let button = Focusable::new(
            FocusId::from("settings.restart"),
            Zone::Content,
            A11y::new(Role::Button, "Restart now"),
            face,
        )
        .on_activate(move |_, cx| restart(cx))
        .build(focus, window, cx);
        row = row.child(button);
    }
    row.into_any_element()
}

/// Save-status line for one section (Saving / Saved / error + Retry).
pub(super) fn save_chip(
    view: &SettingsScreen,
    theme: &Theme,
    section: SettingsSection,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut Context<SettingsScreen>,
) -> Option<AnyElement> {
    match view.vm.save_state(section) {
        SectionSave::Idle => None,
        SectionSave::Saving => Some(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .child("Saving…")
                .into_any_element(),
        ),
        SectionSave::Saved => Some(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .child("Saved")
                .into_any_element(),
        ),
        SectionSave::Failed(message) => {
            let target = cx.weak_entity();
            let face = styles::button(theme, ButtonVariant::Secondary, ButtonSize::Compact)
                .apply(div().flex().items_center().justify_center())
                .child("Retry");
            let retry = Focusable::new(
                FocusId::from(format!("settings.{}.retry", section.id())),
                Zone::Content,
                A11y::new(Role::Button, "Retry save"),
                face,
            )
            .on_activate(move |_, cx| {
                target
                    .update(cx, |view, cx| {
                        view.dispatch(PageIntent::RetrySave(section), cx);
                    })
                    .ok();
            })
            .build(focus, window, cx);
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.spacing(8.0))
                    .child(
                        styles::text(theme, TextRole::Caption)
                            .apply(div())
                            .child(SharedString::from(format!("Not saved: {message}"))),
                    )
                    .child(retry)
                    .into_any_element(),
            )
        }
    }
}
