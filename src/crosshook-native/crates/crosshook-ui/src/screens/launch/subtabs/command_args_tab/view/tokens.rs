//! The custom tokens of the Command Arguments body: heading, help, rows with
//! Up / Down / Remove and their alerts, and "Add token".

use super::*;
use crosshook_widgets::focus::FocusId;
use crosshook_widgets::form::TextInput;
use crosshook_widgets::theme::styles::ButtonVariant;

/// The custom tokens: heading, help, rows with Up / Down / Remove and their
/// alerts, and "Add token".
pub(super) fn custom_tokens(
    frame: &Frame,
    tab: &Entity<CommandArgsTab>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let enabled = frame.method_supported;
    let weak = tab.downgrade();
    let mut block = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .child(text_line(theme, TextRole::Heading, "Custom tokens"))
        .child(text_line(theme, TextRole::Muted, custom::HELP));
    if frame.tokens.is_empty() {
        block = block.child(text_line(theme, TextRole::Muted, custom::EMPTY));
    }
    let last = frame.tokens.len().saturating_sub(1);
    for (index, token) in frame.tokens.iter().enumerate() {
        let n = index + 1;
        let row_id = token.id;
        let error = custom::custom_token_error(&token.value);
        let input = tab.update(cx, |tab, cx| tab.token_input(row_id, window, cx));
        let on_change = {
            let weak = weak.clone();
            move |value: String, _: &mut Window, cx: &mut App| {
                weak.update(cx, |tab, cx| tab.set_token(row_id, value, cx))
                    .ok();
            }
        };
        let field = TextInput::new(
            format!("{PREFIX}.token.{row_id}"),
            &input,
            token.value.clone(),
        )
        .label("Token")
        .placeholder("--nolauncher")
        .disabled(!enabled)
        .invalid(error.is_some())
        .on_change(on_change)
        .build(focus, window, cx);
        let mut actions = div().flex().gap(theme.spacing(6.0));
        for (label, name, suffix, active, kind) in [
            (
                "Up",
                format!("Move custom token {n} up"),
                "up",
                enabled && index > 0,
                TokenAction::Up,
            ),
            (
                "Down",
                format!("Move custom token {n} down"),
                "down",
                enabled && index < last,
                TokenAction::Down,
            ),
            (
                "Remove",
                format!("Remove custom token {n}"),
                "remove",
                enabled,
                TokenAction::Remove,
            ),
        ] {
            let weak = weak.clone();
            actions = actions.child(labelled_button(
                theme,
                FocusId::new(format!("{PREFIX}.token.{row_id}.{suffix}")),
                label,
                &name,
                ButtonVariant::Secondary,
                active,
                move |_, cx| {
                    weak.update(cx, |tab, cx| match kind {
                        TokenAction::Up => tab.move_token(row_id, true, cx),
                        TokenAction::Down => tab.move_token(row_id, false, cx),
                        TokenAction::Remove => tab.remove_token(row_id, cx),
                    })
                    .ok();
                },
                focus,
                window,
                cx,
            ));
        }
        let mut row = div().flex().flex_col().gap(theme.spacing(4.0)).child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(text_line(theme, TextRole::Muted, &n.to_string()))
                .child(div().flex_1().child(field))
                .child(actions),
        );
        if let Some(error) = error {
            row = row.child(alert_line(
                theme,
                format!("{PREFIX}.token.{row_id}.error"),
                &error,
                cx,
            ));
        }
        block = block.child(row);
    }
    let add = {
        let weak = weak.clone();
        button(
            theme,
            FocusId::new(format!("{PREFIX}.token.add")),
            "Add token",
            ButtonVariant::Secondary,
            enabled,
            move |_, cx| {
                weak.update(cx, CommandArgsTab::add_token).ok();
            },
            focus,
            window,
            cx,
        )
    };
    block.child(div().flex().child(add)).into_any_element()
}

/// The row actions of a custom token.
#[derive(Clone, Copy)]
enum TokenAction {
    Up,
    Down,
    Remove,
}
