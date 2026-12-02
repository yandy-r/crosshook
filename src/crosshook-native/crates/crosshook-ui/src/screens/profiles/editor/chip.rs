//! The autosave chip: hidden while idle; "Saving profile...", "Profile
//! saved", "Failed to save" with Retry, or the conflict warning with
//! Resolve. It is a status region; changes are also spoken through the
//! editor's polite live region (see `autosave_view`).

use crosshook_view_model::profile::autosave::{AutosaveStatus, AutosaveTone};
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{LengthToken, Theme};
use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::{ProfileEditorView, ID_PREFIX};

/// Focus id of the chip's Retry / Resolve button.
pub fn action_id() -> String {
    format!("{ID_PREFIX}.autosave.action")
}

fn tone(status: &AutosaveStatus) -> Tone {
    match status.tone {
        AutosaveTone::Idle => Tone::Neutral,
        AutosaveTone::Success => Tone::Success,
        AutosaveTone::Warning => Tone::Warning,
        AutosaveTone::Saving => Tone::Info,
        AutosaveTone::Error => Tone::Danger,
    }
}

impl ProfileEditorView {
    /// The chip and its action, or `None` while idle.
    pub(super) fn chip(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let status = self.autosave_status();
        if !status.is_chip_visible() {
            return None;
        }
        let mut chip = styles::tone(theme, tone(&status))
            .apply(styles::text(theme, TextRole::Caption).apply(div()))
            .id(format!("{ID_PREFIX}.autosave"))
            .role(gpui::Role::Status)
            .aria_label(status.label)
            .debug_selector(|| format!("{ID_PREFIX}.autosave"))
            .border(theme.scaled(1.0))
            .rounded(theme.length(LengthToken::RadiusMd))
            .px(theme.spacing(8.0))
            .py(theme.spacing(2.0));
        if let Some(detail) = &status.detail {
            chip = chip.aria_description(detail.clone());
        }
        let label = match &status.detail {
            Some(detail) if status.tone == AutosaveTone::Error => {
                format!(
                    "{}: {}",
                    status.label,
                    crosshook_widgets::text::one_line(detail, 120)
                )
            }
            _ => status.label.to_owned(),
        };
        let action = self.chip_action(&status, theme, focus, window, cx);
        Some(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(chip.child(label))
                .children(action)
                .into_any_element(),
        )
    }

    fn chip_action(
        &mut self,
        status: &AutosaveStatus,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let conflict = self.conflict_details.is_some();
        let label = match status.tone {
            AutosaveTone::Error => "Retry",
            AutosaveTone::Warning if conflict => "Resolve",
            _ => return None,
        };
        let face = styles::button(theme, ButtonVariant::Secondary, ButtonSize::Compact)
            .apply(div().flex().items_center().justify_center())
            .child(label);
        let view = cx.weak_entity();
        Some(
            Focusable::new(
                action_id(),
                Zone::Content,
                A11y::new(Role::Button, label),
                face,
            )
            .on_activate(move |_, cx| {
                view.update(cx, |view, cx| {
                    if conflict {
                        view.show_conflict(cx);
                    } else {
                        view.retry_autosave(cx);
                    }
                })
                .ok();
            })
            .build(focus, window, cx),
        )
    }
}
