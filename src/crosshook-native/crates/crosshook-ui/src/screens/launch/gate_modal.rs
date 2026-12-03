//! The dependency gate modal (Classic `LaunchDepGateModal.tsx`): missing packages (install,
//! skip, cancel), the running install with its streamed output, the prefix repair, and the
//! busy prefix. It is drawn from the [`LaunchFlow`]'s gate state every frame; the flow opens
//! it when the gate needs an answer and closes it when the gate is idle again.

use crosshook_view_model::launch::{GateIntent, GateState, RepairPrompt};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::{
    DialogRole, DismissPolicy, ModalCx, ModalId, ModalSpec, Overlays,
};
use crosshook_widgets::r#virtual::LogViewState;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, px, AnyElement, App, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Styled as _, Window,
};

use super::flow::LaunchFlow;
use crate::screens::profiles::dialogs;

/// Button suffixes (`overlay.<id>.<suffix>`).
pub const INSTALL: &str = "install";
pub const SKIP: &str = "skip";
pub const CANCEL: &str = "cancel";
pub const REPAIR: &str = "repair";
pub const RETRY: &str = "retry";

/// The modal's accessible name.
pub const MODAL_LABEL: &str = "Prefix dependencies";

/// The modal's title for `state`.
pub fn title(state: &GateState) -> &'static str {
    match state {
        GateState::RepairRequired { .. } => "Prefix Repair Required",
        GateState::Busy { .. } => "Prefix Busy",
        _ => "Missing Prefix Dependencies",
    }
}

/// Opens the modal over `flow`; `None` when the overlay stack is full. The flow may be
/// mid-update, so nothing here reads it until the modal draws.
pub fn open(flow: Entity<LaunchFlow>, overlays: &Overlays, cx: &mut App) -> Option<ModalId> {
    let closed = flow.downgrade();
    // A stable name: the modal moves between states in place.
    let spec = ModalSpec::new(MODAL_LABEL)
        .role(DialogRole::Dialog)
        .dismiss(DismissPolicy::DIALOG)
        .on_dismiss(move |id, _, _, cx| {
            let closed = closed.clone();
            // The flow may be mid-update (it closes the modal itself); answer after it.
            cx.defer(move |cx| {
                closed
                    .update(cx, |flow, cx| flow.gate_modal_closed(id, cx))
                    .ok();
            });
        });
    let content = move |mcx: &ModalCx,
                        focus: &mut FocusLayer,
                        window: &mut Window,
                        cx: &mut App| { content(&flow, mcx, focus, window, cx) };
    overlays.open_modal(spec, content, cx)
}

fn send(flow: &Entity<LaunchFlow>, intent: GateIntent) -> impl Fn(&mut Window, &mut App) + 'static {
    let flow = flow.clone();
    move |_, cx| {
        let intent = intent.clone();
        flow.update(cx, |flow, cx| {
            if matches!(intent, GateIntent::InstallDependencies | GateIntent::Repair) {
                flow.confirm_gate(intent, cx);
            } else {
                flow.gate_intent(intent, cx);
            }
        });
    }
}

fn content(
    flow: &Entity<LaunchFlow>,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let state = flow.read(cx).gate().state().clone();
    let title = title(&state);
    let cancel = |enabled: bool, focus: &mut FocusLayer, window: &mut Window, cx: &mut App| {
        dialogs::button(
            mcx,
            focus,
            CANCEL,
            "Cancel",
            ButtonVariant::Secondary,
            enabled,
            send(flow, GateIntent::Cancel),
            window,
            cx,
        )
    };
    match state {
        GateState::Missing { packages, .. } => {
            let install = dialogs::button(
                mcx,
                focus,
                INSTALL,
                "Install + Launch",
                ButtonVariant::Primary,
                true,
                send(flow, GateIntent::InstallDependencies),
                window,
                cx,
            );
            let skip = dialogs::button(
                mcx,
                focus,
                SKIP,
                "Skip and Launch",
                ButtonVariant::Secondary,
                true,
                send(flow, GateIntent::Skip),
                window,
                cx,
            );
            let cancel = cancel(true, focus, window, cx);
            dialogs::frame(
                &theme,
                title,
                vec![
                    dialogs::paragraph(
                        &theme,
                        "This profile requires WINE prefix dependencies that are not installed. \
                         You can install them now or skip and launch anyway.",
                    ),
                    package_list(&theme, &packages),
                ],
                vec![install, skip, cancel],
            )
        }
        GateState::Installing {
            packages,
            verifying,
            ..
        } => {
            let status = if verifying {
                "Verifying prefix repair..."
            } else {
                "Installing dependencies..."
            };
            let mut body = vec![
                package_list(&theme, &packages),
                dialogs::paragraph(&theme, status),
            ];
            if let Some(log) = flow.read(cx).install_log().cloned() {
                body.push(install_tail(&theme, &log));
            }
            let cancel = cancel(false, focus, window, cx);
            dialogs::frame(&theme, title, body, vec![cancel])
        }
        GateState::RepairRequired {
            status, repairing, ..
        } => {
            let mut body = vec![dialogs::paragraph(
                &theme,
                "CrossHook must restore this prefix's Windows compatibility version before the \
                 game or trainer can launch.",
            )];
            if let Some(error) = status.last_error.as_deref() {
                body.push(
                    styles::text(&theme, TextRole::Body)
                        .apply(div())
                        .text_color(theme.color(crosshook_widgets::theme::ColorToken::Danger))
                        .child(format!("Last repair attempt: {}", one_line(error, 200)))
                        .into_any_element(),
                );
            }
            if let Some(proton) = status.repair_proton.as_ref() {
                body.push(dialogs::paragraph(&theme, proton.notice()));
            }
            if repairing {
                body.push(dialogs::paragraph(&theme, "Repairing prefix..."));
            }
            let repair = dialogs::button(
                mcx,
                focus,
                REPAIR,
                if repairing {
                    "Repairing..."
                } else if status.prompt() == Some(RepairPrompt::Retry) {
                    "Retry Restore + Launch"
                } else {
                    "Restore + Launch"
                },
                ButtonVariant::Primary,
                !repairing,
                send(flow, GateIntent::Repair),
                window,
                cx,
            );
            let cancel = cancel(!repairing, focus, window, cx);
            dialogs::frame(&theme, title, body, vec![repair, cancel])
        }
        GateState::Busy { .. } => {
            let retry = dialogs::button(
                mcx,
                focus,
                RETRY,
                "Try Again",
                ButtonVariant::Primary,
                true,
                send(flow, GateIntent::Retry),
                window,
                cx,
            );
            let cancel = cancel(true, focus, window, cx);
            dialogs::frame(
                &theme,
                title,
                vec![dialogs::paragraph(
                    &theme,
                    "Another job is using this prefix. Try again when it finishes.",
                )],
                vec![retry, cancel],
            )
        }
        GateState::Idle | GateState::Checking { .. } => div().into_any_element(),
    }
}

/// Lines of install output the modal shows (the newest).
pub const INSTALL_TAIL_LINES: usize = 8;

/// The newest install output lines, appended since the last frame included.
fn install_tail(theme: &Theme, log: &LogViewState) -> AnyElement {
    log.flush();
    let lines: Vec<String> = log.read(|ring| {
        let len = ring.shown_len();
        (len.saturating_sub(INSTALL_TAIL_LINES)..len)
            .filter_map(|i| ring.shown(i))
            .map(|line| one_line(&line.text, 160))
            .collect()
    });
    div()
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .debug_selector(|| "launch.gate.install-output".into())
        .children(lines.into_iter().map(|line| {
            styles::text(theme, TextRole::Mono)
                .apply(div())
                .truncate()
                .child(line)
        }))
        .into_any_element()
}

fn package_list(theme: &Theme, packages: &[String]) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(4.0))
        .children(packages.iter().map(|package| {
            styles::text(theme, TextRole::Mono)
                .apply(div())
                .child(one_line(package, 80))
        }))
        .into_any_element()
}
