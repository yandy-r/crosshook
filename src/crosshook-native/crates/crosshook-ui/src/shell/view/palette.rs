//! The command palette uses the modal host for dismissal and focus restoration.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Role, Zone};
use crosshook_widgets::form::{TextInput, TextInputState};
use crosshook_widgets::overlay::{ModalCx, ModalId, ModalSpec, ToastSpec};
use crosshook_widgets::theme::{styles::ButtonVariant, ColorToken, Theme};
use gpui::{
    div, AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, ScrollHandle, StatefulInteractiveElement as _, Styled as _, WeakEntity,
    Window,
};

use super::Shell;
use crate::screens::{library::DetailTab, profiles::dialogs};
use crate::shell::{actions::PaletteMove, commands, Route};

const QUERY: &str = "query";
pub(crate) const CONTEXT: &str = "CommandPalette";

#[derive(Default)]
pub(super) struct Palette {
    modal: Option<ModalId>,
    history: Rc<Cell<(bool, bool)>>,
    recent: Vec<String>,
    save: Option<Rc<dyn Fn(Vec<String>)>>,
}

struct Results {
    query: String,
    selected: usize,
    scroll: ScrollHandle,
}

impl Shell {
    pub(crate) fn configure_palette(
        &mut self,
        recent: Vec<String>,
        save: impl Fn(Vec<String>) + 'static,
    ) {
        self.palette.recent = recent;
        self.palette.save = Some(Rc::new(save));
    }

    pub(super) fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .palette
            .modal
            .is_some_and(|id| self.overlays.is_open(id, cx))
        {
            return;
        }
        let profile = self.command_profile(cx);
        let setup_wizard = self.onboarding.is_some();
        let history = self.palette.history.clone();
        let recent = self.palette.recent.clone();
        let input = cx.new(|cx| TextInputState::new(window, cx));
        let results = Rc::new(RefCell::new(Results {
            query: String::new(),
            selected: 0,
            scroll: ScrollHandle::new(),
        }));
        let shell = cx.weak_entity();
        self.palette.modal = self.overlays.open_modal(
            ModalSpec::new("Command palette").initial_focus(QUERY),
            move |modal, focus, window, cx| {
                draw(
                    modal,
                    focus,
                    window,
                    cx,
                    &shell,
                    &input,
                    &results,
                    commands::Scope {
                        profile: profile.as_deref(),
                        setup_wizard,
                    },
                    &recent,
                    history.get(),
                )
            },
            cx,
        );
    }

    /// Gives the modal builder the latest availability while the shell is rendering.
    pub(super) fn refresh_palette_history(&self) {
        self.palette
            .history
            .set((self.can_go_back(), self.can_go_forward()));
    }

    fn command_profile(&self, cx: &App) -> Option<String> {
        self.hero_page(cx)
            .and_then(|hero| hero.read(cx).view_model().active_profile())
            .or_else(|| self.library.as_ref()?.read(cx).view_model().selected_name())
            .map(str::to_owned)
    }

    fn run_command(
        &mut self,
        modal: ModalId,
        command: commands::Command,
        profile: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.overlays.is_top(modal, cx)
            || !command.enabled((self.can_go_back(), self.can_go_forward()))
        {
            return;
        }
        self.overlays.close(modal, cx);
        // Leave the underlying dialog in charge when the palette was used as a
        // second layer. Help and clearing recency are safe in either case.
        // Run setup wizard over the open wizard falls through to `open_wizard`, which says
        // setup is already running; over any other dialog it waits like navigation does,
        // because a saved wizard lands on the Library.
        use commands::Action::{
            Back, ClearRecent, EditProfile, Forward, LaunchProfile, Route, SetupWizard, Shortcuts,
        };
        let navigates = match command.action {
            Route(_) | Back | Forward | LaunchProfile | EditProfile => true,
            SetupWizard => !self.wizard_open(cx),
            Shortcuts | ClearRecent => false,
        };
        if navigates && self.overlays.depth(cx) > 0 {
            self.overlays.toast(
                ToastSpec::info("Close the open dialog before navigating"),
                cx,
            );
            return;
        }
        match command.action {
            ClearRecent => self.palette.recent.clear(),
            _ => commands::remember(&mut self.palette.recent, command.id),
        }
        if let Some(save) = &self.palette.save {
            save(self.palette.recent.clone());
        }
        match command.action {
            Route(route) => self.navigate(route, window, cx),
            Back => self.go_back(window, cx),
            Forward => self.go_forward(window, cx),
            LaunchProfile | EditProfile => {
                let Some(profile) = profile else { return };
                let tab = if command.action == LaunchProfile {
                    DetailTab::LaunchOptions
                } else {
                    DetailTab::Profiles
                };
                if self.hero_card(profile, cx).is_some() {
                    self.open_hero(profile, tab, window, cx);
                } else {
                    self.overlays.toast(
                        ToastSpec::warning("The selected profile is no longer available"),
                        cx,
                    );
                }
            }
            SetupWizard => self.open_wizard(window, cx),
            Shortcuts => self.open_shortcut_help(cx),
            ClearRecent => {}
        }
    }

    pub(super) fn rename_active_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.route() != Route::Library
            || self.overlays.depth(cx) > 0
            || self.focus.text_input_focused(window, cx)
        {
            return;
        }
        let Some(name) = self.command_profile(cx) else {
            return;
        };
        if let Some(workspace) = self.active_profile_workspace(cx) {
            workspace.update(cx, |workspace, cx| {
                workspace.request_for_profile(
                    name,
                    crate::screens::profiles::workspace::ProfileAction::Rename,
                    cx,
                );
            });
        } else if let Some(library) = &self.library {
            crate::screens::library::rename(library, &name, window, cx);
        }
    }

    fn open_shortcut_help(&self, cx: &mut App) {
        let overlays = self.overlays.downgrade();
        let _ = self.overlays.open_modal(
            ModalSpec::new("Keyboard and controller shortcuts").initial_focus("close"),
            move |modal, focus, window, cx| {
                let theme = Theme::global(cx).clone();
                let id = modal.id;
                let overlays = overlays.clone();
                let close = dialogs::button(
                    modal,
                    focus,
                    "close",
                    "Close",
                    ButtonVariant::Secondary,
                    true,
                    move |_, cx| {
                        if let Some(overlays) = overlays.upgrade() {
                            overlays.close(id, cx);
                        }
                    },
                    window,
                    cx,
                );
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.spacing(8.0))
                    .children(
                        [
                            "Ctrl+K / Super+K — Open the command palette",
                            "F2 — Rename the selected profile in the Library",
                            "Alt+Left / Alt+Right — Back / Forward",
                            "Tab / Shift+Tab — Next / Previous control",
                            "F6 / Shift+F6 or RB / LB — Next / Previous focus zone",
                            "Arrow keys or D-pad — Move the selection",
                            "Home / End — First / Last palette result",
                            "Enter or A — Activate the selected command",
                            "Space — Activate a focused button",
                            "Escape or B — Dismiss the top overlay",
                            "LT / RT — Previous / Next page",
                        ]
                        .map(|text| dialogs::paragraph(&theme, text)),
                    )
                    .child(close)
                    .into_any_element()
            },
            cx,
        );
    }
}

fn focused_result(focus: &FocusLayer, rows: &[FocusId]) -> Option<usize> {
    let focused = focus.zones().focused()?;
    rows.iter().position(|row| row == focused)
}

#[allow(clippy::too_many_arguments)]
fn draw(
    modal: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
    shell: &WeakEntity<Shell>,
    input: &Entity<TextInputState>,
    results: &Rc<RefCell<Results>>,
    scope: commands::Scope<'_>,
    recent: &[String],
    history: (bool, bool),
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let (query, selected, scroll) = {
        let results = results.borrow();
        (
            results.query.clone(),
            results.selected,
            results.scroll.clone(),
        )
    };
    let profile = scope.profile;
    let commands = commands::matching(&query, scope, recent);
    let enabled: Vec<_> = commands
        .iter()
        .enumerate()
        .filter_map(|(index, command)| command.enabled(history).then_some(index))
        .collect();
    let enabled_ids: Vec<_> = enabled
        .iter()
        .map(|&index| modal.focus_id(commands[index].id))
        .collect();
    let active = focused_result(focus, &enabled_ids)
        .unwrap_or_else(|| selected.min(enabled.len().saturating_sub(1)));
    let highlighted = enabled.get(active).copied();
    let id = modal.id;
    let run = {
        let shell = shell.clone();
        let profile = profile.map(str::to_owned);
        move |command, window: &mut Window, cx: &mut App| {
            shell
                .update(cx, |shell, cx| {
                    shell.run_command(id, command, profile.as_deref(), window, cx);
                })
                .ok();
        }
    };
    let field = TextInput::new(modal.focus_id(QUERY).as_str().to_owned(), input, query)
        .label("Search commands")
        .placeholder("Search commands")
        .zone(Zone::Overlay)
        .layer(modal.layer)
        .on_change({
            let shell = shell.clone();
            let results = results.clone();
            move |value, _, cx| {
                let mut results = results.borrow_mut();
                results.query = value;
                results.selected = 0;
                results.scroll.scroll_to_item(0);
                shell.update(cx, |_, cx| cx.notify()).ok();
            }
        })
        .on_submit({
            let run = run.clone();
            let selected = highlighted.map(|index| commands[index]);
            move |window, cx| {
                if let Some(command) = selected {
                    run(command, window, cx);
                }
            }
        })
        .build(focus, window, cx);

    let rows = commands
        .iter()
        .enumerate()
        .map(|(index, &command)| {
            let title = command.title(profile);
            let active = highlighted == Some(index);
            let enabled = command.enabled(history);
            let run = run.clone();
            let row = div()
                .px(theme.spacing(10.0))
                .py(theme.spacing(6.0))
                .rounded(theme.scaled(6.0))
                .bg(theme.color(if active {
                    ColorToken::AccentSoft
                } else {
                    ColorToken::Surface
                }))
                .text_color(theme.color(if enabled {
                    ColorToken::Text
                } else {
                    ColorToken::TextSubtle
                }))
                .child(title.clone());
            modal
                .focusable(
                    command.id,
                    A11y::new(Role::ListBoxOption, title).selected(active),
                    row,
                )
                .disabled(!enabled)
                .on_activate(move |window, cx| run(command, window, cx))
                .build(focus, window, cx)
        })
        .collect::<Vec<_>>();

    let enabled_titles: Vec<_> = enabled
        .iter()
        .map(|&index| commands[index].title(profile))
        .collect();
    let count = enabled.len();
    let results = results.clone();
    let shell = shell.clone();
    let list = div()
        .id("command-results")
        .role(gpui::Role::ListBox)
        .aria_label("Commands")
        .max_h(theme.scaled(280.0))
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .children(rows)
        .children(
            (commands.is_empty()).then(|| dialogs::paragraph(&theme, "No matching commands.")),
        );
    // A plain `div` role is invisible to the recorded accessibility tree: record the list.
    #[cfg(any(test, feature = "test-support"))]
    crosshook_widgets::a11y::snapshot::record_element(
        modal.focus_id("results").as_str().to_owned(),
        None,
        &list,
        false,
        cx,
    );
    div()
        .key_context(CONTEXT)
        .on_action(move |action: &PaletteMove, window, cx| {
            if count == 0 {
                return;
            }
            shell
                .update(cx, |shell, cx| {
                    let focused = focused_result(&shell.focus, &enabled_ids);
                    let next = {
                        let mut results = results.borrow_mut();
                        let current = focused.unwrap_or_else(|| results.selected.min(count - 1));
                        let next = match action {
                            PaletteMove::Up => current.saturating_sub(1),
                            PaletteMove::Down => (current + 1).min(count - 1),
                            PaletteMove::First => 0,
                            PaletteMove::Last => count - 1,
                        };
                        results.selected = next;
                        results.scroll.scroll_to_item(enabled[next]);
                        next
                    };
                    if focused.is_some() {
                        shell.focus.focus(&enabled_ids[next], window, cx);
                    }
                    shell.announcer.polite(&enabled_titles[next], cx);
                    cx.notify();
                })
                .ok();
        })
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .child(field)
        .child(list)
        .into_any_element()
}
