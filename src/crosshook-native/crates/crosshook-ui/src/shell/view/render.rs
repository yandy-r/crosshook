//! Rendering: build every focusable in Tab order (sidebar, header, page, inspector, console),
//! then place each region at the rectangle [`ShellLayout::regions`] gives it.
//!
//! Regions are positioned absolutely from the pure layout, so the drawn shell and the snapshot
//! geometry cannot diverge, and a resize only moves rectangles: no flex negotiation between
//! panes.

use crosshook_widgets::focus::Focusable;
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    canvas, div, px, AnyElement, Context, CursorStyle, Div, InteractiveElement as _, IntoElement,
    MouseButton, MouseMoveEvent, NavigationDirection, ParentElement as _, Render, Styled as _,
    Window,
};

use super::{assist, chrome, panels, reveal, Drag, DragKind, Shell};
use crate::shell::actions::{
    NavigateBack, NavigateForward, NextRoute, OpenCommandPalette, OpenSettings, PreviousRoute,
    RenameActiveProfile, SkipToContent, ToggleSidebar, SHELL_CONTEXT,
};
use crate::shell::layout::{ConsoleMode, Rect, ShellLayout};
use crate::shell::Route;
use crosshook_widgets::overlay::{DismissOverlay, DismissOverlayBack};

/// Thickness of the drag strips on the inspector's and the drawer's edge, in logical pixels.
const HANDLE: f32 = 6.0;

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Theme::sync_viewport(window, cx);
        self.ensure_proton_manager(cx);
        self.ensure_community(window, cx);
        self.ensure_compatibility(window, cx);
        self.ensure_discover(window, cx);
        self.ensure_host_tools(window, cx);
        self.ensure_health(window, cx);
        self.ensure_install(window, cx);
        // Before `begin_frame` clears the registry: it still holds the last drawn frame.
        self.apply_pending_focus(window, cx);
        if let Some(workspace) = self.active_profile_workspace(cx) {
            let editor = workspace.read(cx).editor().clone();
            editor.update(cx, |editor, cx| {
                editor.apply_pending_focus(&mut self.focus, window, cx);
            });
        }
        self.focus.begin_frame(window, cx);
        self.focus.track_scroll(&self.sidebar_scroll, |id| {
            reveal::scroller_for(id) == Some(reveal::Scroller::Sidebar)
        });
        self.focus.track_scroll(&self.page_scroll, |id| {
            reveal::scroller_for(id) == Some(reveal::Scroller::Page)
        });
        let size = window.viewport_size();
        let viewport = (f32::from(size.width), f32::from(size.height));
        // The breakpoints are in UI units: the `[ui] scale` override leaves less room, as a
        // smaller window would.
        let layout = self.ensure_layout(Theme::global(cx).ui_viewport(size));
        if let Some(settings) = self.settings_page().cloned() {
            let settings = settings.read(cx);
            if let Some(choice) = settings.controller_choice() {
                let enabled = settings.resolved_controller(cx);
                self.apply_controller_choice(choice, enabled, cx);
            }
        }
        let theme = Theme::global(cx).clone();
        let scale = f32::from(theme.scaled(1.0));
        let console_mode = self.console_mode(layout, cx);
        let hero = self.hero_page(cx).cloned();
        let library = self.library_page().cloned();
        // Classic keeps the Library inspector beside Hero Detail and hides only the context
        // rail in detail mode (`contextRailVariants.ts`, YAN-3229).
        let drawn_layout = ShellLayout {
            context_rail: layout.context_rail && hero.is_none(),
            console: console_mode,
            ..layout
        };
        let mut regions = drawn_layout.regions(viewport, self.prefs, scale);
        // Controller mode gives the bottom of the body to the prompt legend.
        let legend = self.controller_mode().then(|| {
            (
                assist::split_legend(regions.body, scale),
                self.prompt_context(window, cx),
            )
        });
        if let Some(((body, _), _)) = legend {
            regions.body = body;
        }
        self.legend = legend.map(|(_, context)| context);
        if let Some(context) = self.legend {
            self.recheck_legend(context, window);
        }
        self.drawn = Some((regions, scale));
        if let Some(screen) = &self.library {
            let inspector = library.is_some() && regions.inspector.is_some();
            let context = library.is_some() && regions.context_rail.is_some();
            if screen.read(cx).rail_visibility_changed(inspector, context) {
                let screen = screen.downgrade();
                cx.defer(move |cx| {
                    screen
                        .update(cx, |view, cx| {
                            view.set_rail_visibility(inspector, context, cx);
                        })
                        .ok();
                });
            }
        }
        self.log_route_switch(window);

        // Build in Tab order: the skip link is the first Tab stop.
        let skip_link = assist::skip_link(self).build(&mut self.focus, window, cx);
        let sidebar = chrome::sidebar(self, &theme, layout.sidebar, cx);
        let header = chrome::header(self, &theme);
        let page = panels::page(self, &theme);
        let warning = panels::instance_warning(self, &theme);
        let strip = HANDLE * scale;
        let inspector_handle = regions
            .inspector
            .map(|rect| panels::inspector_handle(self, (strip, rect.h)));
        let drawer_handle = (console_mode == ConsoleMode::Drawer)
            .then(|| panels::drawer_handle(self, (regions.console.w, strip)));
        let sidebar = self.build_all(sidebar, window, cx);
        let header = self.build_all(header, window, cx);
        // The warning is drawn above the page, so register its Dismiss before
        // the page controls: Tab reaches it first.
        let warning = self.build_all(warning, window, cx);
        let instance_warning =
            (!warning.is_empty()).then(|| panels::instance_warning_strip(&theme, warning));
        let metadata_banner = self.metadata_banner(&theme, cx);
        let warning = (instance_warning.is_some() || metadata_banner.is_some()).then(|| {
            div()
                .flex()
                .flex_col()
                .children(metadata_banner)
                .children(instance_warning)
                .into_any_element()
        });
        // The Library's nag banners sit between the warning and the page card
        // (YAN-904): their controls register after the warning's and before
        // the page's. The call registers them, so it runs before the page builds.
        let notices = self.library_nags(&theme, window, cx);
        let page = self.build_all(page, window, cx);
        if let Some(hero) = &hero {
            let scroll = hero.read(cx).scroll_handle().clone();
            self.focus.track_scroll(&scroll, |id| {
                let id = id.as_str();
                // `launch.`: the Launch options tab's launch section and sub-tabs (YAN-3032).
                id.starts_with("hero.")
                    || id.starts_with("launch.")
                    || id.starts_with("profile-editor.")
                    || id.starts_with("profile-workspace.")
            });
            self.close_hero_if_gone(window, cx);
        }
        let banner = hero.is_none();
        let ported = match hero {
            Some(hero) => {
                let ctx = self.hero_context(cx);
                Some(crate::screens::hero::build(
                    &hero,
                    &ctx,
                    &mut self.focus,
                    window,
                    cx,
                ))
            }
            None if self.route() == Route::Community => self.build_community(&theme, window, cx),
            None if self.host_tools_page().is_some() => self.build_host_tools(window, cx),
            None if self.route() == Route::Health => self.build_health(&theme, window, cx),
            None if self.route() == Route::Compatibility => {
                self.build_compatibility(&theme, window, cx)
            }
            None => match (
                self.library_page().cloned(),
                self.proton_manager_page().cloned(),
                self.settings_page().cloned(),
                self.install_page().cloned(),
                self.discover_page().cloned(),
            ) {
                (Some(screen), _, _, _, _) => Some(crate::screens::library::build(
                    &screen,
                    &mut self.focus,
                    window,
                    cx,
                )),
                (None, Some(screen), _, _, _) => {
                    let scroll = screen.read(cx).scroll_handle().clone();
                    self.focus.track_scroll(&scroll, |id| {
                        id.as_str()
                            .starts_with(crate::screens::proton_manager::FOCUS_PREFIX)
                    });
                    Some(crate::screens::proton_manager::build(
                        &screen,
                        &mut self.focus,
                        window,
                        cx,
                    ))
                }
                (None, None, Some(screen), _, _) => Some(crate::screens::settings::build(
                    &screen,
                    &mut self.focus,
                    window,
                    cx,
                )),
                (None, None, None, Some(screen), _) => {
                    let scroll = screen.read(cx).scroll_handle().clone();
                    self.focus.track_scroll(&scroll, |id| {
                        id.as_str()
                            .starts_with(crate::screens::install::FOCUS_PREFIX)
                    });
                    Some(crate::screens::install::build(
                        &screen,
                        &mut self.focus,
                        window,
                        cx,
                    ))
                }
                (None, None, None, None, Some(screen)) => {
                    let scroll = screen.read(cx).scroll_handle().clone();
                    self.focus.track_scroll(&scroll, |id| {
                        id.as_str()
                            .starts_with(crate::screens::discover::FOCUS_PREFIX)
                    });
                    Some(crate::screens::discover::build(
                        &screen,
                        &mut self.focus,
                        window,
                        cx,
                    ))
                }
                (None, None, None, None, None) => None,
            },
        };
        if let Some(settings) = self.settings_page().cloned() {
            let scroll = settings.read(cx).scroll_handle();
            self.focus.track_scroll(&scroll, |id| {
                let id = id.as_str();
                id.starts_with("settings.") && !id.starts_with("settings.nav.")
            });
        }
        let inspector_handle = inspector_handle.map(|f| f.build(&mut self.focus, window, cx));
        let inspector = regions.inspector.map(|_| match &library {
            Some(library) => crate::screens::library::inspector::build(
                library,
                &theme,
                &mut self.focus,
                window,
                cx,
            ),
            None => panels::inspector(&theme).into_any_element(),
        });
        let context_rail = regions.context_rail.map(|_| match &library {
            Some(library) => crate::screens::library::context_rail::build(
                library,
                &theme,
                &mut self.focus,
                window,
                cx,
            ),
            None => panels::context_rail(&theme).into_any_element(),
        });
        let drawer_handle = drawer_handle.map(|f| f.build(&mut self.focus, window, cx));
        let console = crate::screens::console::build(
            &self.console.clone(),
            Self::console_frame(layout, console_mode),
            &self.host.detail,
            drawer_handle.map(|h| edge(h, Edge::Top, scale)),
            &mut self.focus,
            window,
            cx,
        );

        // The skip link first: the registry follows the element tree.
        let mut root = div()
            .size_full()
            .relative()
            .child(assist::skip_link_anchor(skip_link));
        root = root
            .child(
                self.region("sidebar", regions.sidebar)
                    .child(chrome::sidebar_frame(
                        &theme,
                        layout.sidebar,
                        sidebar,
                        &self.sidebar_scroll,
                        self.collections_count(),
                        self.collections_empty_text(),
                    )),
            )
            .child(
                self.region("header", regions.header)
                    .child(chrome::header_frame(
                        &theme,
                        self.route(),
                        header,
                        self.background_status(&theme, cx),
                    )),
            )
            .child(self.region("body", regions.body).child(match ported {
                Some(content) => {
                    panels::ported_frame(&theme, self.route(), banner, warning, notices, content)
                }
                None => panels::page_frame(&theme, self, warning, page).into_any_element(),
            }));
        if let Some(rect) = regions.inspector {
            root = root.child(
                self.region("inspector", rect)
                    .children(inspector)
                    .children(inspector_handle.map(|h| edge(h, Edge::Left, scale))),
            );
        }
        root = root.child(self.region("console", regions.console).child(console));
        if let Some(rect) = regions.context_rail {
            root = root.child(self.region("context-rail", rect).children(context_rail));
        }
        if self.skip_link_visible() {
            root = root.child(assist::skip_link_pill(self, &theme));
        }
        // The live regions take no space and no focus.
        root = root.child(self.announcer.view());
        // Overlays last: their controls register after the base UI and paint above it.
        self.refresh_palette_history();
        let overlays = self.overlays.clone();
        if let Some(layers) = overlays.render(&mut self.focus, window, cx) {
            root = root.child(layers);
        }
        // Above the overlays: inside a dialog the legend shows its A/B entries.
        if let Some(((_, strip), context)) = legend {
            root = root.child(assist::legend_strip(
                &theme,
                self.controller_layout(cx),
                context,
                strip,
                cx,
            ));
        }
        let root = root.bg(theme.color(ColorToken::Bg));
        let root = self
            .focus
            .install(root, |shell: &mut Shell| &mut shell.focus, cx);
        // After the focus layer: both set the key context (see `Overlays::install`).
        let root = overlays.install(root, cx);
        self.wire(div().size_full().child(root), layout, cx)
    }
}

/// Which edge of its region a drag strip sits on.
#[derive(Clone, Copy)]
enum Edge {
    Left,
    Top,
}

/// Places a resize strip on `edge`, with the matching resize cursor.
fn edge(handle: AnyElement, edge: Edge, scale: f32) -> Div {
    let strip = div().absolute().child(handle);
    match edge {
        Edge::Left => strip
            .left_0()
            .top_0()
            .bottom_0()
            .w(px(HANDLE * scale))
            .cursor(CursorStyle::ResizeLeftRight),
        Edge::Top => strip
            .left_0()
            .right_0()
            .top_0()
            .h(px(HANDLE * scale))
            .cursor(CursorStyle::ResizeUpDown),
    }
}

impl Shell {
    fn build_all(
        &mut self,
        items: Vec<Focusable>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        items
            .into_iter()
            .map(|item| item.build(&mut self.focus, window, cx))
            .collect()
    }

    /// An absolutely placed, clipped region. With a probe set, its bounds are recorded during
    /// prepaint.
    fn region(&self, name: &'static str, rect: Rect) -> Div {
        let region = div()
            .absolute()
            .left(px(rect.x))
            .top(px(rect.y))
            .w(px(rect.w))
            .h(px(rect.h))
            .overflow_hidden();
        match &self.probe {
            Some(probe) => {
                let probe = probe.clone();
                region.child(
                    canvas(
                        move |bounds, _, _| {
                            probe.borrow_mut().insert(name, bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
            }
            None => region,
        }
    }

    /// Logs how long the last route switch took, once the frame drawing it is presented.
    fn log_route_switch(&mut self, window: &Window) {
        if let Some(started) = self.switch_started.take() {
            let route = self.route().info().id;
            window.on_next_frame(move |_, _| {
                let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
                tracing::info!(route, elapsed_ms, "route switched");
            });
        }
    }

    /// The shell's actions, mouse navigation buttons and the drag handlers.
    fn wire(&self, root: Div, layout: ShellLayout, cx: &mut Context<Self>) -> Div {
        root.key_context(SHELL_CONTEXT)
            .on_action(cx.listener(|shell, _: &NavigateBack, window, cx| {
                if shell.history_input_allowed(window, cx) {
                    shell.go_back(window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|shell, _: &NavigateForward, window, cx| {
                if shell.history_input_allowed(window, cx) {
                    shell.go_forward(window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|shell, _: &OpenSettings, window, cx| {
                shell.navigate(Route::Settings, window, cx);
            }))
            // Escape reaches the shell only with no overlay open (the overlay host propagates).
            .on_action(cx.listener(|shell, _: &DismissOverlay, window, cx| {
                if shell.launch_options_up(window, cx) {
                    return;
                }
                if !shell.exit_hero(window, cx) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|shell, _: &DismissOverlayBack, window, cx| {
                shell.gamepad_back(window, cx);
            }))
            .on_action(cx.listener(|shell, _: &SkipToContent, window, cx| {
                shell.skip_to_content(window, cx);
            }))
            // LT and RT (controller only): the neighbouring route, unless a dialog is open.
            .on_action(cx.listener(|shell, _: &PreviousRoute, window, cx| {
                shell.cycle_route(false, window, cx);
            }))
            .on_action(cx.listener(|shell, _: &NextRoute, window, cx| {
                shell.cycle_route(true, window, cx);
            }))
            .on_action(cx.listener(|shell, _: &OpenCommandPalette, window, cx| {
                shell.open_palette(window, cx);
            }))
            .on_action(cx.listener(|shell, _: &RenameActiveProfile, window, cx| {
                shell.rename_active_profile(window, cx);
            }))
            .on_action(cx.listener(|shell, _: &ToggleSidebar, _, cx| shell.toggle_sidebar(cx)))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|shell, _, window, cx| {
                    if shell.history_input_allowed(window, cx) {
                        shell.go_back(window, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|shell, _, window, cx| {
                    if shell.history_input_allowed(window, cx) {
                        shell.go_forward(window, cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |shell, event: &MouseMoveEvent, _, cx| {
                shell.drag_to(event, layout, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|shell, _, _, cx| shell.end_drag(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|shell, _, _, cx| shell.end_drag(cx)),
            )
    }

    /// Starts dragging the inspector's or the drawer's edge at `position` (window pixels along
    /// the drag axis).
    pub(super) fn begin_drag(&mut self, kind: DragKind, position: f32) {
        let start = self.drawn_size(kind);
        self.drag = Some(Drag {
            kind,
            origin: position,
            start,
        });
    }

    fn drag_to(&mut self, event: &MouseMoveEvent, layout: ShellLayout, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else {
            return;
        };
        // The button was released outside the window: finish with the last value.
        if event.pressed_button != Some(MouseButton::Left) {
            self.end_drag(cx);
            return;
        }
        let scale = f32::from(Theme::global(cx).scaled(1.0));
        let (position, visible) = match drag.kind {
            DragKind::Inspector => (f32::from(event.position.x), layout.inspector),
            DragKind::Drawer => (
                f32::from(event.position.y),
                layout.console == ConsoleMode::Drawer,
            ),
        };
        if !visible {
            // The pane went away mid-drag (a resize or route change): keep what was set.
            self.end_drag(cx);
            return;
        }
        // Both grow toward the window's top-left: left for the inspector, up for the drawer.
        let delta = ((drag.origin - position) / scale).round() as i64;
        let value = i64::from(drag.start) + delta;
        match drag.kind {
            DragKind::Inspector => self.set_inspector_width(value, false, cx),
            DragKind::Drawer => self.set_drawer_height(value, false, cx),
        }
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.persist();
            cx.notify();
        }
    }
}
