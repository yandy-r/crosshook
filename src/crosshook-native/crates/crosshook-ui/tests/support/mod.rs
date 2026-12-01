//! Example views for ports to follow. Nothing here is wired into the shipping UI.

use crosshook_ui::testing::FixtureApp;
use crosshook_view_model::{
    settings::{LogFilter, SettingsField, SettingsFields, SettingsIntent, SettingsViewModel},
    ViewModel,
};
use crosshook_widgets::{
    focus::{A11y, FocusLayer, Focusable, Role, Zone},
    overlay::{ConfirmSpec, Overlays},
    r#virtual::{LogChunk, LogView, LogViewState},
    theme::{fonts::UI_FAMILY, ColorToken, Theme},
};
use gpui::{
    div, px, App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Window,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_kit::TestSupportExt as _;

#[derive(Clone, Copy)]
pub enum Route {
    Library,
    Settings,
    Logs,
}

impl Route {
    fn key(self) -> &'static str {
        match self {
            Self::Library => "library",
            Self::Settings => "settings",
            Self::Logs => "logs",
        }
    }
}

pub struct ExampleData {
    profiles: Vec<String>,
    limit: String,
    logs: Vec<String>,
}

impl ExampleData {
    pub fn load(fixture: &FixtureApp) -> anyhow::Result<Self> {
        let profiles = &fixture.app().stores().profiles;
        Ok(Self {
            profiles: profiles
                .list()?
                .into_iter()
                .map(|name| profiles.load(&name).map(|profile| profile.game.name))
                .collect::<Result<_, _>>()?,
            limit: fixture
                .app()
                .stores()
                .settings
                .load()?
                .recent_files_limit
                .to_string(),
            logs: std::fs::read_to_string(fixture.root().join("launch.log"))?
                .lines()
                .map(ToOwned::to_owned)
                .collect(),
        })
    }
}

pub struct Shell {
    route: Route,
    profiles: Vec<String>,
    focus: FocusLayer,
    overlays: Overlays,
    limit: Entity<InputState>,
    settings: SettingsViewModel,
    log: LogViewState,
}

impl Shell {
    pub fn new(
        data: ExampleData,
        route: Route,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let limit = cx.new(|cx| InputState::new(window, cx).default_value(data.limit.clone()));
        let settings = SettingsViewModel::new(SettingsFields {
            profiles_directory: String::new(),
            recent_files_limit: data.limit.clone(),
            log_filter: LogFilter::Info,
        });
        cx.subscribe(&limit, |shell, input, change, cx| {
            if matches!(change, InputEvent::Change) {
                let value = input.read(cx).value().to_string();
                shell
                    .settings
                    .reduce(SettingsIntent::EditRecentFilesLimit(value));
                cx.notify();
            }
        })
        .detach();

        let overlays = Overlays::new(cx);
        overlays.attach(window, cx, |shell: &mut Self| &mut shell.focus);
        let log = LogViewState::default();
        log.push(LogChunk::Lines(data.logs));
        Self {
            route,
            profiles: data.profiles,
            focus: FocusLayer::new(route.key(), cx),
            overlays,
            limit,
            settings,
            log,
        }
    }

    // Tests inject a line just as a shell event bridge would.
    #[allow(dead_code)]
    pub fn append_log(&self, text: &str) {
        self.log.push(LogChunk::Lines(vec![text.to_owned()]));
    }

    fn nav(
        &mut self,
        id: &'static str,
        label: &'static str,
        route: Route,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let this = cx.entity().downgrade();
        button(id, label, Zone::Sidebar)
            .on_activate(move |window, cx| {
                this.update(cx, |this, cx| {
                    this.route = route;
                    this.focus.set_route(route.key(), window, cx);
                    cx.notify();
                })
                .ok();
            })
            .build(&mut self.focus, window, cx)
    }
}

fn button(id: &'static str, label: &'static str, zone: Zone) -> Focusable {
    Focusable::new(
        id,
        zone,
        A11y::new(Role::Button, label),
        div().w(px(114.)).px_2().py_1().child(label),
    )
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let theme = Theme::global(cx);
        let background = theme.color(ColorToken::Bg);
        let foreground = theme.color(ColorToken::Text);
        let panel = theme.color(ColorToken::Surface);
        let nav = div()
            .flex()
            .flex_col()
            .gap_2()
            .bg(panel)
            .p_3()
            .child(self.nav("nav.library", "Library", Route::Library, window, cx))
            .child(self.nav("nav.settings", "Settings", Route::Settings, window, cx))
            .child(self.nav("nav.logs", "Logs", Route::Logs, window, cx));

        let content = div().flex_1().flex().flex_col().gap_3().p_4();
        let content = match self.route {
            Route::Library => content
                .id("screen.library")
                .test_support()
                .child(div().text_xl().child("Library"))
                .child(
                    button("library.open-dialog", "Open dialog", Zone::Content)
                        .on_activate({
                            let overlays = self.overlays.clone();
                            move |_, cx| {
                                overlays
                                    .confirm_then(
                                        ConfirmSpec::new("Fixture dialog", "Keep these changes?"),
                                        cx,
                                        |_, _, _| {},
                                    )
                                    .expect("open fixture dialog");
                            }
                        })
                        .build(&mut self.focus, window, cx),
                )
                .children(self.profiles.iter().enumerate().map(|(i, profile)| {
                    div()
                        .id(("profile", i))
                        .test_support()
                        .role(gpui::Role::ListItem)
                        .aria_label(profile.clone())
                        .p_2()
                        .bg(panel)
                        .child(profile.clone())
                }))
                .into_any_element(),
            Route::Settings => {
                let field = Focusable::new(
                    "settings.limit",
                    Zone::Content,
                    A11y::new(Role::TextInput, "Recent files limit"),
                    Input::new(&self.limit)
                        .id("settings.limit.input")
                        .aria_label("Recent files limit"),
                )
                .handle(self.limit.focus_handle(cx));
                let this = cx.entity().downgrade();
                let validate = button("settings.validate", "Validate", Zone::Content)
                    .on_activate(move |_, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.settings.reduce(SettingsIntent::Submit);
                            cx.notify();
                        });
                    })
                    .build(&mut self.focus, window, cx);
                let mut settings = content
                    .id("screen.settings")
                    .test_support()
                    .child(div().text_xl().child("Settings"))
                    .child("Recent files limit")
                    .child(field.build(&mut self.focus, window, cx))
                    .child(validate);
                if let Some(error) = self.settings.form().error(SettingsField::RecentFilesLimit) {
                    settings = settings.child(
                        div()
                            .id("settings.limit.error")
                            .test_support()
                            .role(gpui::Role::Alert)
                            .aria_label(error.to_owned())
                            .child(error.to_owned()),
                    );
                }
                settings.into_any_element()
            }
            Route::Logs => content
                .id("screen.logs")
                .test_support()
                .child(div().text_xl().child("Launch Log"))
                .child(div().flex_1().min_h_0().child(
                    LogView::new("launch-log", "Launch log lines", &self.log).build(
                        &mut self.focus,
                        window,
                        cx,
                    ),
                ))
                .into_any_element(),
        };
        let mut root = div()
            .size_full()
            .flex()
            .text_color(foreground)
            .font_family(UI_FAMILY)
            .bg(background)
            .child(nav)
            .child(content);
        if let Some(layers) = self.overlays.render(&mut self.focus, window, cx) {
            root = root.child(layers);
        }
        let root = self
            .focus
            .install(root, |shell: &mut Self| &mut shell.focus, cx);
        self.overlays.install(root, cx)
    }
}

pub fn build(
    data: ExampleData,
    route: Route,
) -> impl FnOnce(&mut Window, &mut App) -> Entity<Shell> {
    move |window, cx| cx.new(|cx| Shell::new(data, route, window, cx))
}
