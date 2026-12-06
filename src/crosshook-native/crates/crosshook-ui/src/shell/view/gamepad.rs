//! Controller input inside the shell: attaching the [`Gamepad`] source, dispatching its intents
//! as the equivalent keyboard input, B's back policy and the trigger-led route cycling.
//!
//! The controller has exactly the keyboard's authority. Directions, A and the bumpers are real
//! keystrokes, so every focused widget sees the keys it already handles; B is the overlay
//! layer's back dismissal and the triggers are the shell's route actions. The source itself
//! knows nothing about routes or overlays (see `crate::input::gamepad`).

use crosshook_view_model::settings::{ControllerChoice, SettingsSection};
use crosshook_widgets::focus::{Dir, Zone};
use crosshook_widgets::icons::PadLayout;
use crosshook_widgets::overlay::DismissOverlayBack;
use crosshook_widgets::theme::Theme;
use gpui::{Action, App, Context, Entity, Keystroke, Subscription, Window};

use super::Shell;
use crate::input::gamepad::{Gamepad, GamepadIntent};
use crate::screens::settings::nav_focus_id;
use crate::shell::actions::{NextRoute, PreviousRoute};
use crate::shell::route::{GamepadBackBehavior, Route};

/// The controller source attached to the shell, with what keeps it delivering: the event
/// subscription and the window-activation tracking. Dropping it stops delivery.
pub(super) struct GamepadLink {
    /// Held only so the source lives as long as the shell.
    entity: Entity<Gamepad>,
    _inventory: Subscription,
    _subscription: Subscription,
    _activation: Subscription,
}

/// Dispatches `action` on the focused element, at the end of the effect cycle (gpui defers it).
fn dispatch(action: impl Action, window: &mut Window, cx: &mut App) {
    window.dispatch_action(action.boxed_clone(), cx);
}

impl Shell {
    /// Starts the controller reader and attaches it to the shell. Only a reader that cannot be
    /// spawned fails here: keyboard navigation is unaffected either way, and the log carries
    /// the fixed `SpawnError` text and no cause.
    pub(crate) fn start_gamepad(
        &mut self,
        choice: ControllerChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.controller_choice = choice;
        match Gamepad::start(cx) {
            Ok(gamepad) => self.attach_gamepad(&gamepad, window, cx),
            Err(error) => tracing::info!("gamepad input unavailable: {error}"),
        }
    }

    /// Attaches a controller source: from now on its intents are dispatched as this shell's
    /// keyboard input (see [`Shell::handle_gamepad`]) and it follows the window's activation.
    /// The shell keeps the entity and both subscriptions, so dropping it stops delivery; an
    /// earlier source is replaced. Tests attach a [`Gamepad::from_receiver`] over a synthetic
    /// channel this way and never start the reader.
    pub fn attach_gamepad(
        &mut self,
        gamepad: &Entity<Gamepad>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let subscription = cx.subscribe_in(gamepad, window, Self::on_gamepad_intent);
        let activation = Gamepad::track_window_activation(gamepad, window, cx);
        let inventory = cx.observe(gamepad, |_, _, cx| cx.notify());
        gamepad.update(cx, |gamepad, _| {
            gamepad.set_enabled(self.controller_choice != ControllerChoice::Off);
        });
        self.gamepad = Some(GamepadLink {
            entity: gamepad.clone(),
            _inventory: inventory,
            _subscription: subscription,
            _activation: activation,
        });
    }

    pub(super) fn apply_controller_choice(
        &mut self,
        choice: ControllerChoice,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        self.gamepad_on = enabled;
        if self.controller_choice != choice {
            self.controller_choice = choice;
            if let Some(link) = &self.gamepad {
                link.entity.update(cx, |gamepad, _| {
                    gamepad.set_enabled(choice != ControllerChoice::Off);
                });
            }
        }
    }

    pub(super) fn controller_layout(&self, cx: &App) -> PadLayout {
        self.gamepad.as_ref().map_or(self.host.pad_layout, |link| {
            link.entity.read(cx).layout(self.host.pad_layout)
        })
    }

    /// Whether a controller source is attached (the reader started in controller mode, or a
    /// test's synthetic source). The `library_gamepad` bench probe requires it.
    pub(crate) fn gamepad_attached(&self) -> bool {
        self.gamepad.is_some()
    }

    /// The shell's side of a controller intent: B and the triggers move focus without a
    /// keystroke, so the landing is marked as navigation input (the ring shows as after a key).
    fn on_gamepad_intent(
        &mut self,
        _: &Entity<Gamepad>,
        intent: &GamepadIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let choice = self
            .settings_page()
            .and_then(|settings| settings.read(cx).controller_choice())
            .unwrap_or(self.controller_choice);
        if choice == ControllerChoice::Off {
            return;
        }
        if choice == ControllerChoice::Auto {
            crate::input::gamepad::engage_auto(cx);
        }
        if !self.gamepad_on {
            self.gamepad_on = true;
            let mut options = *Theme::global(cx).options();
            options.controller_mode = true;
            if cx.try_global::<gpui_component::Theme>().is_some() {
                crate::app::apply_theme(options, cx);
            } else {
                Theme::set_global(Theme::global(cx).with_options(options), cx);
            }
            cx.refresh_windows();
        }
        let intent = *intent;
        if matches!(
            intent,
            GamepadIntent::Back | GamepadIntent::RoutePrevious | GamepadIntent::RouteNext
        ) {
            self.focus.mark_navigation_input();
        }
        // Deferred out of this update: a keystroke (and the action it resolves to) re-enters
        // the shell through its listeners, and a dirty window is drawn first, neither of which
        // may happen while the shell is leased here.
        window.defer(cx, move |window, cx| {
            Self::handle_gamepad(intent, window, cx);
        });
    }

    /// Dispatches one controller intent as the equivalent keyboard input: the D-pad and the
    /// stick are the arrow keys, A is Enter, LB and RB are Shift+F6 and F6, B is the overlay
    /// layer's back dismissal (an open overlay closes it, else B goes back by the route's
    /// policy) and LT and RT are the shell's route actions. Input for an inactive window is
    /// dropped.
    ///
    /// Takes no shell state on purpose: call it only while the shell is not leased, as the
    /// dispatched keys and actions update the shell.
    pub fn handle_gamepad(intent: GamepadIntent, window: &mut Window, cx: &mut App) {
        if !window.is_window_active() {
            return;
        }
        let key = match intent {
            GamepadIntent::Move(Dir::Up) => "up",
            GamepadIntent::Move(Dir::Down) => "down",
            GamepadIntent::Move(Dir::Left) => "left",
            GamepadIntent::Move(Dir::Right) => "right",
            GamepadIntent::Confirm => "enter",
            GamepadIntent::ContextMenu => "menu",
            GamepadIntent::ZonePrevious => "shift-f6",
            GamepadIntent::ZoneNext => "f6",
            GamepadIntent::Back => return dispatch(DismissOverlayBack, window, cx),
            GamepadIntent::RoutePrevious => return dispatch(PreviousRoute, window, cx),
            GamepadIntent::RouteNext => return dispatch(NextRoute, window, cx),
        };
        // The only keystrokes ever parsed are these compile-time constants.
        window.dispatch_keystroke(Keystroke::parse(key).expect("a static keystroke"), cx);
    }

    /// Gamepad B at the shell, by the route's declared back policy
    /// (`GamepadRouteContract::back`): `ContentThenHistory` returns focus to the content zone
    /// first, and at the content root goes back in the history.
    ///
    /// Bound to the overlay layer's `DismissOverlayBack`: with an overlay open the overlay host
    /// closes the top one and stops the action, so it reaches the shell only once every overlay
    /// is closed. The modal check guards a scope opened outside the host.
    pub fn gamepad_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.history_input_allowed(window, cx) {
            return;
        }
        // Inside Hero's Launch options tab, B first returns to the Hero tab strip (M3-08).
        if self.launch_options_up(window, cx) {
            return;
        }
        if self.route() == Route::Settings
            && self
                .focus
                .zones()
                .focused()
                .is_some_and(|id| id.as_str().starts_with("settings.launchers."))
        {
            let entry = nav_focus_id(SettingsSection::ManageLaunchers).into();
            self.focus.mark_navigation_input();
            if self.focus.focus_and_reveal(&entry, window, cx) {
                cx.notify();
                return;
            }
        }
        match self.route().info().gamepad.back {
            GamepadBackBehavior::ContentThenHistory => {
                let in_content = self.focus.zones().focused().is_none()
                    || self.focus.zones().zone() == Zone::Content;
                if in_content && self.hero_page(cx).is_some() {
                    // Hero's tab entries are one level: B leaves the page past them.
                    self.leave_hero(window, cx);
                } else if in_content {
                    self.go_back(window, cx);
                } else {
                    self.skip_to_content(window, cx);
                }
            }
        }
    }

    /// LT (`forward` is `false`) and RT: the previous or the next route in [`Route::ALL`] order,
    /// wrapping at both ends, as an ordinary navigation (recorded in the history, which clears
    /// the forward stack). Inert while a modal scope or any overlay is open: B closes those
    /// first, so a trigger never switches routes under a dialog.
    pub fn cycle_route(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.zones().modal().is_some() || self.overlays.depth(cx) > 0 {
            return;
        }
        self.navigate(adjacent_route(self.route(), forward), window, cx);
    }
}

/// The route after (`forward`) or before `route` in [`Route::ALL`] order, wrapping at both ends.
pub(super) fn adjacent_route(route: Route, forward: bool) -> Route {
    let len = Route::ALL.len();
    let index = Route::ALL
        .iter()
        .position(|candidate| *candidate == route)
        .expect("every route is registered in Route::ALL");
    Route::ALL[(index + if forward { 1 } else { len - 1 }) % len]
}
