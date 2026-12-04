//! Native Library menu and rails, driven through the real shell.

use std::time::Duration;

use crosshook_view_model::library::selection::{
    Details, Effect, History, Intent, LaunchRow, Selection,
};
use crosshook_widgets::overlay::DismissOverlayBack;
use gpui::{Modifiers, MouseButton};

use super::*;
use crate::bridge::EffectRunner;
use crate::input::gamepad::GamepadIntent;

thread_local! {
    static TILE_RENDERS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

pub(in super::super) fn count_tile_render(name: &str) {
    TILE_RENDERS.with(|renders| renders.borrow_mut().push(name.to_owned()));
}

#[gpui::test]
fn menu_triggers_restore_grid_focus_and_actions_target_the_opening_profile(
    cx: &mut TestAppContext,
) {
    let (view, cx, harness) = open(cx, library_backend(), true);
    cx.simulate_resize(size(px(1920.), px(1080.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    focus(&view, cx, super::super::grid::GRID_ID);
    cx.simulate_keystrokes("right");
    cx.run_until_parked();

    let depth =
        |cx: &mut VisualTestContext| view.read_with(cx, |shell, cx| shell.overlays().depth(cx));
    let focused = |cx: &mut VisualTestContext| {
        view.read_with(cx, |shell, _| shell.focus().zones().focused().cloned())
    };
    for key in ["shift-f10", "menu"] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        assert_eq!(depth(cx), 1, "{key}");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(depth(cx), 0);
        assert_eq!(
            focused(cx),
            Some(FocusId::from(super::super::grid::GRID_ID))
        );
    }

    cx.update(|window, cx| Shell::handle_gamepad(GamepadIntent::ContextMenu, window, cx));
    cx.run_until_parked();
    assert_eq!(depth(cx), 1, "controller Y");
    cx.dispatch_action(DismissOverlayBack);
    cx.run_until_parked();
    assert_eq!(depth(cx), 0);
    assert_eq!(
        focused(cx),
        Some(FocusId::from(super::super::grid::GRID_ID))
    );

    let card = cx
        .debug_bounds("library.first-card")
        .expect("first game card");
    cx.simulate_mouse_down(card.center(), MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(depth(cx), 1, "context click at {card:?}");
    cx.simulate_keystrokes("end home f enter");
    cx.run_until_parked();
    assert_eq!(depth(cx), 0);
    assert_eq!(
        harness.backend.borrow().favorite_saves,
        [("alpha".into(), true)]
    );
    assert_eq!(
        focused(cx),
        Some(FocusId::from(super::super::grid::GRID_ID))
    );

    send(&view, cx, LibraryIntent::SetViewMode(LibraryViewMode::List));
    focus(&view, cx, super::super::list::LIST_ID);
    // Classic `handleLaunch`: Launch is the first item and opens Hero Detail's launch tab.
    cx.simulate_keystrokes("shift-f10 home enter");
    cx.run_until_parked();
    assert_eq!(
        *harness.details.borrow(),
        [("alpha".into(), DetailTab::LaunchOptions)]
    );
    cx.simulate_keystrokes("shift-f10 home down enter");
    cx.run_until_parked();
    assert_eq!(
        *harness.details.borrow(),
        [
            ("alpha".into(), DetailTab::LaunchOptions),
            ("alpha".into(), DetailTab::Overview)
        ]
    );
}

/// A right click on a card while another control holds focus (YAN-2723): dismissing the menu
/// returns focus to the card's grid or list, not to the control focused before the click.
#[gpui::test]
fn dismissing_a_pointer_menu_returns_focus_to_the_originating_card(cx: &mut TestAppContext) {
    let (view, cx, _harness) = open(cx, library_backend(), true);
    cx.simulate_resize(size(px(1920.), px(1080.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let depth =
        |cx: &mut VisualTestContext| view.read_with(cx, |shell, cx| shell.overlays().depth(cx));
    let focused = |cx: &mut VisualTestContext| {
        view.read_with(cx, |shell, _| shell.focus().zones().focused().cloned())
    };

    for (mode, container) in [
        (LibraryViewMode::Grid, super::super::grid::GRID_ID),
        (LibraryViewMode::List, super::super::list::LIST_ID),
    ] {
        send(&view, cx, LibraryIntent::SetViewMode(mode));
        focus(&view, cx, super::super::toolbar::SEARCH_ID);
        assert_eq!(
            focused(cx),
            Some(FocusId::from(super::super::toolbar::SEARCH_ID))
        );
        let card = cx
            .debug_bounds("library.first-card")
            .expect("first game card");
        cx.simulate_mouse_down(card.center(), MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(depth(cx), 1, "{mode:?}: context click at {card:?}");
        cx.simulate_keystrokes("down escape");
        cx.run_until_parked();
        assert_eq!(depth(cx), 0, "{mode:?}");
        assert_eq!(
            focused(cx),
            Some(FocusId::from(container)),
            "{mode:?}: focus returns to the originating card"
        );
    }
}

/// Classic's card, menu and inspector Launch all call `handleLaunch`, which only opens Hero
/// Detail's launch-options tab; nothing starts until Launch Game is pressed there (YAN-2791).
#[gpui::test]
fn menu_launch_opens_the_launch_options_tab_even_for_a_running_profile(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx, library_backend(), true);
    cx.simulate_resize(size(px(1920.), px(1080.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    focus(&view, cx, super::super::grid::GRID_ID);
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    harness
        .events
        .send(UiEvent::Session(SessionEvent::Started {
            session_id: SessionId::new("s1"),
            profile_name: Some("beta".into()),
            kind: SessionKind::Game,
            seq: 1,
        }))
        .expect("send");
    cx.run_until_parked();

    // Launch stays the first item and is enabled: the launch tab is where a running game
    // is explained, as for the card's Launch button.
    cx.simulate_keystrokes("shift-f10 home enter");
    cx.run_until_parked();
    assert_eq!(
        *harness.details.borrow(),
        [("beta".into(), DetailTab::LaunchOptions)],
        "the menu's Launch opens the launch options tab instead of starting the game"
    );
    assert_eq!(
        view.read_with(cx, |shell, cx| shell.overlays().depth(cx)),
        0,
        "the menu closed and no gate or dialog opened"
    );
}

#[gpui::test]
fn inspector_launch_opens_the_launch_options_tab(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx, library_backend(), true);
    focus(&view, cx, super::super::grid::GRID_ID);
    // The cursor selects the card the inspector shows.
    cx.simulate_keystrokes("right");
    cx.run_until_parked();

    focus(&view, cx, "library.inspector.launch");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        *harness.details.borrow(),
        [("beta".into(), DetailTab::LaunchOptions)],
        "the inspector's Launch opens the launch options tab instead of starting the game"
    );
}

#[gpui::test]
fn changing_selection_reuses_the_rendered_neighbor_tiles(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, library_backend(), true);
    cx.simulate_resize(size(px(1920.), px(1080.)));
    cx.run_until_parked();
    focus(&view, cx, super::super::grid::GRID_ID);
    // The first keyboard event switches input modality, which GPUI refreshes in full.
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    TILE_RENDERS.with(|renders| renders.borrow_mut().clear());
    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    TILE_RENDERS.with(|renders| {
        let renders = renders.borrow();
        assert!(renders.iter().any(|name| name == "alpha"));
        assert!(!renders.iter().any(|name| name == "gamma"), "{renders:?}");
    });
}

pub(super) struct FakeSelection(pub(super) Rc<RefCell<Vec<Effect>>>);

impl EffectRunner<Selection> for FakeSelection {
    fn run(&self, effect: Effect) -> LocalFuture<Option<Intent>> {
        self.0.borrow_mut().push(effect.clone());
        let result = match effect {
            Effect::LoadReadiness => Intent::ReadinessLoaded(Err(fail())),
            Effect::LoadDetails { token, .. } => Intent::DetailsLoaded(
                token,
                Box::new(Details {
                    profile: Ok(Default::default()),
                    health: Err(fail()),
                }),
            ),
            Effect::LoadHistory { token, .. } => {
                let today = chrono::NaiveDate::from_ymd_opt(2026, 3, 9).unwrap();
                Intent::HistoryLoaded(
                    token,
                    Ok(History::new(
                        today,
                        vec![LaunchRow {
                            started: "03/09/26 08:30".into(),
                            finished: None,
                            local_date: Some(today),
                            status: "succeeded".into(),
                            method: "Steam".into(),
                        }],
                    )),
                )
            }
        };
        Box::pin(ready(Some(result)))
    }
}

#[gpui::test]
fn shell_sizes_show_the_selected_rails_and_only_game_exit_refreshes_history(
    cx: &mut TestAppContext,
) {
    let (mut host, harness) = shell_host(library_backend(), true);
    let effects = Rc::new(RefCell::new(Vec::new()));
    host.library.as_mut().unwrap().selection = Some(Rc::new(FakeSelection(effects.clone())));
    let (view, cx) = open_host(cx, host);
    let probe = Rc::new(RefCell::new(std::collections::HashMap::new()));
    view.update(cx, |shell, cx| {
        shell.set_probe(probe.clone());
        cx.notify();
    });
    send(&view, cx, LibraryIntent::Select(Some("alpha".into())));
    for (w, h, inspector, context) in [
        (1099., 800., None, false),
        (1280., 800., Some(280.), false),
        (1920., 1080., Some(320.), false),
        (3299., 1440., Some(320.), false),
        (3300., 1440., Some(320.), true),
        (3440., 1440., Some(320.), true),
    ] {
        probe.borrow_mut().clear();
        cx.simulate_resize(size(px(w), px(h)));
        cx.run_until_parked();
        let measured = probe.borrow();
        assert_eq!(
            measured.get("inspector").map(|r| r.size.width.as_f32()),
            inspector,
            "{w}"
        );
        assert_eq!(measured.contains_key("context-rail"), context, "{w}");
    }

    effects.borrow_mut().clear();
    for (profile, seq) in [("beta", 1), ("alpha", 2)] {
        harness
            .events
            .send(UiEvent::GameExited {
                profile: profile.into(),
                event: SessionEvent::Exited {
                    session_id: SessionId::new(profile),
                    seq,
                },
            })
            .unwrap();
    }
    cx.run_until_parked();
    assert!(matches!(&effects.borrow()[..], [Effect::LoadHistory { name, .. }] if name == "alpha"));
    probe.borrow_mut().clear();
    cx.executor().advance_clock(Duration::from_secs(60));
    cx.run_until_parked();
    assert!(probe.borrow().is_empty(), "idle should draw zero frames");
}

/// The controller legend lists Y only where the focused control has a context menu (YAN-813).
#[gpui::test]
fn the_controller_legend_offers_y_only_on_a_control_with_a_context_menu(cx: &mut TestAppContext) {
    use crate::input::gamepad::{Gamepad, GamepadDeviceId, PadControl, PadEvent};
    use gpui::AppContext as _;

    let (view, cx, _harness) = open(cx, library_backend(), true);
    cx.simulate_resize(size(px(1920.), px(1080.)));
    let (tx, rx) = tokio::sync::mpsc::channel(crate::bridge::gamepad::CHANNEL_CAPACITY);
    let gamepad = cx.update(|_, cx| cx.new(|cx| Gamepad::from_receiver(rx, cx)));
    view.update_in(cx, |shell, window, cx| {
        shell.attach_gamepad(&gamepad, window, cx);
    });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert!(view
        .read_with(cx, |shell, _| shell.drawn_legend())
        .is_none());

    let device = GamepadDeviceId(1);
    let button = PadControl::DPadDown;
    tx.try_send(PadEvent::ButtonPressed { device, button })
        .unwrap();
    tx.try_send(PadEvent::ButtonReleased { device, button })
        .unwrap();
    cx.run_until_parked();
    let context_menu = |cx: &mut VisualTestContext| {
        view.read_with(cx, |shell, _| shell.drawn_legend())
            .expect("controller mode draws the legend")
            .context_menu
    };

    focus(&view, cx, "library.search");
    assert!(!context_menu(cx), "the search field has no menu");
    focus(&view, cx, super::super::grid::GRID_ID);
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert!(context_menu(cx), "a focused card offers Y");
}
