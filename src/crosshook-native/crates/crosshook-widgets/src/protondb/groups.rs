//! The community recommendation groups of the ProtonDB card: title, summary, variables with Copy
//! and "Apply Suggested Env Vars", launch options with Copy, and notes.

use crosshook_view_model::launch::options::protondb::{supporting_text, RecommendationGroup};
use crosshook_view_model::launch::options::CopyLabel;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};

use super::{ProtonDbCard, LINE_MAX};
use crate::focus::FocusLayer;
use crate::parts::{button, code_line, text_line};
use crate::text::one_line;
use crate::theme::styles::{ButtonVariant, TextRole};
use crate::theme::Theme;

impl ProtonDbCard<'_> {
    /// The label of item `key`'s Copy button.
    fn copy_text(&self, key: &str, idle: &'static str) -> &'static str {
        match self.state.copy_label(key) {
            Some(CopyLabel::Copy) | None => idle,
            Some(label) => label.text(),
        }
    }

    /// One community recommendation group.
    pub(super) fn recommendation_group(
        &self,
        group: &RecommendationGroup,
        index: usize,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let key = group.key(index);
        let id = format!("group.{index}");
        let mut parts: Vec<AnyElement> =
            vec![
                text_line(theme, TextRole::Body, &one_line(&group.title, LINE_MAX))
                    .into_any_element(),
            ];
        if !group.summary.is_empty() {
            parts.push(
                text_line(theme, TextRole::Muted, &one_line(&group.summary, LINE_MAX))
                    .into_any_element(),
            );
        }
        for (row, env) in group.env_vars.iter().enumerate() {
            parts.push(self.copy_item(
                &format!("{}={}", env.key, env.value),
                &supporting_text(&env.source_label, env.supporting_report_count),
                format!("{key}:{}", env.key),
                &format!("{id}.env.{row}"),
                "Copy",
                theme,
                focus,
                window,
                cx,
            ));
        }
        if let (false, Some(on_apply)) = (group.env_vars.is_empty(), self.on_apply.clone()) {
            let applying = self.state.applying_group() == Some(key.as_str());
            let (group, card_key) = (group.clone(), key.clone());
            parts.push(button(
                theme,
                self.focus_id(&format!("{id}.apply")),
                if applying {
                    "Applying…"
                } else {
                    "Apply Suggested Env Vars"
                },
                ButtonVariant::Primary,
                // One apply at a time, and none while a confirmation is open.
                self.editable
                    && self.state.applying_group().is_none()
                    && self.state.pending_overwrite().is_none(),
                move |window, cx| on_apply(&group, &card_key, window, cx),
                focus,
                window,
                cx,
            ));
        }
        for (row, option) in group.launch_options.iter().enumerate() {
            let text = option.text.trim();
            if text.is_empty() {
                continue;
            }
            parts.push(self.copy_item(
                text,
                &supporting_text(&option.source_label, option.supporting_report_count),
                format!("{key}:launch:{row}"),
                &format!("{id}.launch.{row}"),
                "Copy Launch Options",
                theme,
                focus,
                window,
                cx,
            ));
        }
        for note in &group.notes {
            parts.push(
                text_line(theme, TextRole::Muted, &one_line(&note.text, LINE_MAX))
                    .into_any_element(),
            );
            if !note.source_label.is_empty() {
                parts.push(
                    text_line(
                        theme,
                        TextRole::Caption,
                        &one_line(&note.source_label, LINE_MAX),
                    )
                    .into_any_element(),
                );
            }
        }
        div()
            .id(self.id(&id))
            .flex()
            .flex_col()
            .gap(theme.spacing(6.0))
            .children(parts)
            .into_any_element()
    }

    /// A copyable line: the code text, its note, and Copy (when the card can copy).
    #[allow(clippy::too_many_arguments)] // Every argument is a distinct input; a builder would only rename them.
    fn copy_item(
        &self,
        text: &str,
        note: &str,
        copy_key: String,
        id: &str,
        idle: &'static str,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let copy = self.on_copy.clone().map(|on_copy| {
            let (text, key) = (text.to_owned(), copy_key.clone());
            button(
                theme,
                self.focus_id(&format!("{id}.copy")),
                self.copy_text(&copy_key, idle),
                ButtonVariant::Secondary,
                true,
                move |window, cx| on_copy(&key, &text, window, cx),
                focus,
                window,
                cx,
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(2.0))
            .child(code_line(theme, self.id(&format!("{id}.code")), text))
            .when(!note.is_empty(), |item| {
                item.child(text_line(
                    theme,
                    TextRole::Caption,
                    &one_line(note, LINE_MAX),
                ))
            })
            .when_some(copy, |item, copy| item.child(div().flex().child(copy)))
            .into_any_element()
    }
}
