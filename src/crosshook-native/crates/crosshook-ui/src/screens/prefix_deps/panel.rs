//! Controller-accessible package rows, actions and bounded install output.

use crosshook_view_model::launch::{DependencyState, RestoreState};
use crosshook_view_model::prefix_deps::Action;
use crosshook_widgets::a11y::Region;
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::parts::observed;
use crosshook_widgets::r#virtual::LogView;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, SurfaceKind, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Div, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::PrefixDepsPanel;
use crate::bridge::TOOL_INSTALL_COMMAND;

impl PrefixDepsPanel {
    /// Draws inside the Hero's existing focus and scroll scope.
    pub(crate) fn build(
        panel: &Entity<Self>,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let theme = Theme::global(cx).clone();
        let mut painter = Panel {
            panel,
            theme: &theme,
            focus,
            window,
            cx,
        };
        painter.build()
    }
}

pub(super) struct Panel<'a> {
    panel: &'a Entity<PrefixDepsPanel>,
    pub(super) theme: &'a Theme,
    focus: &'a mut FocusLayer,
    window: &'a mut Window,
    pub(super) cx: &'a mut App,
}

impl Panel<'_> {
    fn build(&mut self) -> Option<AnyElement> {
        let view = self.panel.read(self.cx);
        let model = &view.model;
        let no_packages = model.scope().required_packages.is_empty();
        let no_prefix = model.scope().prefix_path.is_empty();
        if no_packages && no_prefix {
            return None;
        }

        let repair = self.repair();
        let mut root = styles::surface(self.theme, SurfaceKind::Panel)
            .apply(div())
            .debug_selector(|| "prefix-deps".into())
            .id("prefix-deps.panel")
            .role(gpui::Role::Group)
            .aria_label("Prefix Dependencies")
            .flex()
            .flex_col()
            .gap(self.theme.spacing(10.0))
            .p(self.theme.spacing(16.0))
            .child(
                styles::text(self.theme, TextRole::Heading)
                    .apply(div())
                    .child("Prefix Dependencies"),
            )
            .children(repair);

        let model = &self.panel.read(self.cx).model;
        let status = model.snapshot();
        if no_prefix {
            const NO_PREFIX: &str =
                "Set a Wine prefix or Steam compatdata path to manage dependencies.";
            root = root.child(observed(
                self.caption(NO_PREFIX)
                    .id("prefix-deps.no-prefix")
                    .role(gpui::Role::Note)
                    .aria_label(NO_PREFIX),
            ));
        } else if !status.loaded {
            root = root.child(self.caption("Reading prefix status…"));
        } else if status.repair.is_none() {
            root = root.child(self.caption("Windows-version repair status is unavailable. Installation is blocked until it can be verified."));
        }
        if no_packages {
            const EMPTY: &str = "No prefix dependencies are declared for this profile.";
            root = root.child(observed(
                self.caption(EMPTY)
                    .id("prefix-deps.empty")
                    .role(gpui::Role::Note)
                    .aria_label(EMPTY),
            ));
            if !no_prefix {
                root = root.child(div().flex().child(self.refresh_button()));
            }
        } else {
            root = root.child(self.packages());
        }
        let model = &self.panel.read(self.cx).model;
        if let Some(error) = model.error() {
            let error = error.to_owned();
            root = root.child(
                Region::Alert.named(
                    self.message(error.clone(), ColorToken::Danger)
                        .id("prefix-deps.error"),
                    error,
                    self.cx,
                ),
            );
        }
        if let Some(done) = model.completion() {
            let text = match done.restore_state {
                RestoreState::Pending => {
                    "Installation ended with Windows-version recovery still pending."
                }
                RestoreState::Failed => {
                    "Installation ended, but the Windows-version restore failed."
                }
                _ if done.install_succeeded => "Dependencies installed.",
                _ => "Installation failed. See the install log for details.",
            };
            root = root.child(self.caption(text));
        }
        root = root.children(self.install_log());
        Some(root.into_any_element())
    }

    fn packages(&mut self) -> Div {
        let model = &self.panel.read(self.cx).model;
        let status = model.snapshot();
        let tool = status.tool_caption();
        let tool_notice = status.tool_notice.clone();
        let tool_known = status.tool_known;
        let tool_missing = status.tool.is_none();
        let loaded = status.loaded;
        let offline = status.offline;
        let packages_known = status.packages_known;
        let rows: Vec<_> = model
            .packages()
            .map(|(name, state)| (name.to_owned(), state))
            .collect();
        let missing = model.missing();
        let mut result = div().flex().flex_col().gap(self.theme.spacing(8.0));
        if let Some(tool) = tool {
            result = result.child(self.note("prefix-deps.tool", tool));
        }
        if let Some(notice) = tool_notice {
            result = result.child(self.note("prefix-deps.tool-notice", notice));
        } else if tool_missing && tool_known {
            let clipboard = self.panel.read(self.cx).clipboard.clone();
            result = result
                .child(self.caption("Install Winetricks or Protontricks on the host. On Steam, Protontricks can be installed with pipx if Wine and Winetricks are available."))
                .child(self.button("copy", "Copy Protontricks install command", true, move |_, cx| {
                    clipboard.write_text(TOOL_INSTALL_COMMAND, cx);
                }));
        } else if loaded && !tool_known {
            result = result.child(self.note(
                "prefix-deps.tool-unavailable",
                "Host dependency tool detection is unavailable.".to_owned(),
            ));
        }
        if offline {
            result =
                result.child(self.caption(
                    "Offline mode is on. Turn it off before retrying a dependency download.",
                ));
        }
        if loaded && !packages_known {
            result = result.child(self.caption(
                "Saved dependency status is unavailable. Check the prefix for current results.",
            ));
        }

        for (index, (name, state)) in rows.into_iter().enumerate() {
            let summary = format!("{} · {}", one_line(&name, 80), dependency_label(state));
            let mut row = div()
                .id(("prefix-deps.package-row", index))
                .role(gpui::Role::Group)
                .aria_label(summary.clone())
                .flex()
                .items_center()
                .justify_between()
                .gap(self.theme.spacing(8.0))
                .child(self.caption(summary));
            if matches!(
                state,
                DependencyState::Missing | DependencyState::InstallFailed
            ) {
                let label = if state == DependencyState::InstallFailed {
                    "Retry"
                } else {
                    "Install"
                };
                row = row.child(self.action(
                    &format!("package.{index}"),
                    &format!("{label} {name}"),
                    Action::Install(vec![name]),
                ));
            }
            result = result.child(row);
        }

        let mut actions = div().flex().flex_wrap().gap(self.theme.spacing(8.0));
        let checking = self.panel.read(self.cx).model.active() == Some(&Action::Check);
        actions = actions.child(self.action(
            "check",
            if checking { "Checking…" } else { "Check Now" },
            Action::Check,
        ));
        if !missing.is_empty() {
            let label = format!("Install All Missing ({})", missing.len());
            actions = actions.child(self.action("install-all", &label, Action::Install(missing)));
        }
        result.child(actions.child(self.refresh_button()))
    }

    fn refresh_button(&mut self) -> AnyElement {
        let entity = self.panel.downgrade();
        self.button("refresh", "Refresh Status", true, move |_, cx| {
            entity.update(cx, PrefixDepsPanel::refresh).ok();
        })
    }

    fn install_log(&mut self) -> Option<Div> {
        let view = self.panel.read(self.cx);
        let log = view.log.clone()?;
        let installing = matches!(view.model.active(), Some(Action::Install(_)));
        let expanded = view.show_full_log;
        log.flush();
        let (tail, evicted) = log.read(|ring| {
            let end = ring.shown_len();
            let tail = (end.saturating_sub(6)..end)
                .filter_map(|index| ring.shown(index))
                .map(|row| one_line(&row.text, 200))
                .collect::<Vec<_>>();
            (tail, ring.evicted())
        });
        let mut result = div().flex().flex_col().gap(self.theme.spacing(6.0));
        if installing {
            result = result.child(
                div()
                    .flex()
                    .items_center()
                    .gap(self.theme.spacing(8.0))
                    .text_color(self.theme.color(ColorToken::AccentStrong))
                    .when(self.theme.animates(), |row| {
                        row.child(
                            gpui_component::spinner::Spinner::new()
                                .color(self.theme.color(ColorToken::Accent)),
                        )
                    })
                    .child("Installing dependencies…")
                    .id("prefix-deps.progress")
                    .role(gpui::Role::ProgressIndicator)
                    .aria_label("Installing dependencies"),
            );
        }
        if evicted > 0 {
            result = result.child(self.caption(format!(
                "{evicted} earlier log lines were removed from the live buffer."
            )));
        }
        if expanded {
            let clipboard = self.panel.read(self.cx).clipboard.clone();
            result = result.child(
                div().h(self.theme.scaled(240.0)).child(
                    LogView::new("prefix-deps.log", "Dependency install log", &log)
                        .on_copy(move |text, _, cx| clipboard.write_text(&text, cx))
                        .build(self.focus, self.window, self.cx),
                ),
            );
        } else {
            if tail.is_empty() && installing {
                result = result.child(self.caption("Waiting for output…"));
            }
            result = result.children(tail.into_iter().map(|line| {
                styles::text(self.theme, TextRole::Mono)
                    .apply(div())
                    .truncate()
                    .child(line)
            }));
        }
        let entity = self.panel.downgrade();
        Some(result.child(self.button(
            "log.toggle",
            if expanded {
                "Hide Full Log"
            } else {
                "Show Full Log"
            },
            true,
            move |_, cx| {
                entity
                    .update(cx, |view, cx| {
                        view.show_full_log = !view.show_full_log;
                        cx.notify();
                    })
                    .ok();
            },
        )))
    }

    pub(super) fn model(&self) -> &crosshook_view_model::prefix_deps::PrefixDeps {
        &self.panel.read(self.cx).model
    }

    pub(super) fn caption(&self, text: impl Into<gpui::SharedString>) -> Div {
        styles::text(self.theme, TextRole::Body)
            .apply(div())
            .child(text.into())
    }

    /// A caption screen readers reach as a note named by its text.
    pub(super) fn note(&self, id: &'static str, text: String) -> AnyElement {
        observed(
            self.caption(text.clone())
                .id(id)
                .role(gpui::Role::Note)
                .aria_label(text),
        )
    }

    pub(super) fn message(&self, text: impl Into<gpui::SharedString>, color: ColorToken) -> Div {
        self.caption(text).text_color(self.theme.color(color))
    }

    pub(super) fn action(&mut self, id: &str, label: &str, action: Action) -> AnyElement {
        let enabled = self.model().allows(&action);
        let panel = self.panel.downgrade();
        self.button(id, label, enabled, move |_, cx| {
            panel
                .update(cx, |panel, cx| panel.act(action.clone(), cx))
                .ok();
        })
    }

    fn button(
        &mut self,
        id: &str,
        label: &str,
        enabled: bool,
        activate: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let label = one_line(label, 100);
        let selector = format!("prefix-deps.{id}");
        let label_selector = format!("{selector}.label");
        let face = styles::button(self.theme, ButtonVariant::Secondary, ButtonSize::Regular)
            .apply(div().id("button-face"), enabled)
            .flex()
            .items_center()
            .justify_center()
            .when(!enabled, |face| face.opacity(0.55))
            .debug_selector(move || selector)
            .child(
                div()
                    .debug_selector(move || label_selector)
                    .child(label.clone()),
            );
        Focusable::new(
            format!("prefix-deps.{id}"),
            Zone::Content,
            A11y::new(Role::Button, label),
            face,
        )
        .disabled(!enabled)
        .on_activate(activate)
        .build(self.focus, self.window, self.cx)
    }
}

fn dependency_label(state: DependencyState) -> &'static str {
    match state {
        DependencyState::Unknown => "Unknown",
        DependencyState::Installed => "Installed",
        DependencyState::Missing => "Missing",
        DependencyState::InstallFailed => "Install failed",
        DependencyState::CheckFailed => "Check failed",
        DependencyState::UserSkipped => "Skipped",
    }
}
