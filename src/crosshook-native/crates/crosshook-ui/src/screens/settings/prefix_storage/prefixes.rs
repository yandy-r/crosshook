//! The scanned-prefix table: a size-sort toggle over a culled
//! [`VirtualList`] (fixed row height), so thousands of prefixes cost only
//! the visible rows. Rows are read-only; the list is one focus stop.

use std::rc::Rc;

use crosshook_view_model::settings::prefix_storage::{PrefixRow, StorageIntent};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::r#virtual::{ItemContext, VirtualList};
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, px, AnyElement, App, Context, IntoElement as _,
    ParentElement as _, SharedString, Styled as _, Window,
};

use super::super::SettingsScreen;
use super::bytes;

/// Focus id of the sort toggle.
pub const SORT_ID: &str = "settings.storage.sort";
/// Id of the prefix list.
pub const LIST_ID: &str = "settings.storage.prefixes";
/// Row height before scaling.
pub const ROW_HEIGHT: f32 = 64.0;
/// Profile names shown per row before "+N more".
const PROFILES_SHOWN: usize = 3;
/// Most rows shown before the list scrolls.
const VISIBLE_ROWS: usize = 6;

impl SettingsScreen {
    pub(super) fn prefixes_block(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows: Rc<Vec<PrefixRow>> = self.storage_vm.sorted_prefixes();
        let sort = self.screen_button(
            SORT_ID.to_owned(),
            self.storage_vm.size_order().label().to_owned(),
            ButtonVariant::Ghost,
            rows.len() > 1,
            |view, cx| view.storage_send(StorageIntent::ToggleSizeOrder, cx),
            focus,
            window,
            cx,
        );
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(theme.spacing(8.0))
            .child(
                styles::text(theme, TextRole::Eyebrow)
                    .apply(div())
                    .child(SharedString::from(format!("PREFIXES ({})", rows.len()))),
            )
            .child(sort);
        let block = div()
            .flex()
            .flex_col()
            .gap(theme.spacing(6.0))
            .child(header);
        if rows.is_empty() {
            return block
                .child(super::muted(
                    theme,
                    "No CrossHook-managed prefixes were found.",
                ))
                .into_any_element();
        }
        let row_height = theme.scaled(ROW_HEIGHT);
        self.storage_rows.set_count(rows.len());
        self.storage_rows.set_row_height(row_height);
        let render = {
            let (theme, rows) = (theme.clone(), rows.clone());
            move |ctx: ItemContext, _: &mut Window, _: &mut App| -> AnyElement {
                match rows.get(ctx.index) {
                    Some(row) => item(&theme, row, &ctx),
                    None => div().into_any_element(),
                }
            }
        };
        let list = VirtualList::new(LIST_ID, "Scanned prefixes", &self.storage_rows, render)
            .build(focus, window, cx);
        let visible = rows.len().min(VISIBLE_ROWS) as f32;
        block
            .child(div().h(row_height * visible + px(2.0)).child(list))
            .into_any_element()
    }
}

fn item(theme: &Theme, row: &PrefixRow, ctx: &ItemContext) -> AnyElement {
    let profiles = match row.profiles.len() {
        0 => "No profile references".to_owned(),
        1..=PROFILES_SHOWN => format!("Profiles: {}", row.profiles.join(", ")),
        n => format!(
            "Profiles: {} +{} more",
            row.profiles[..PROFILES_SHOWN].join(", "),
            n - PROFILES_SHOWN
        ),
    };
    let mut title = div().flex().items_center().gap(theme.spacing(8.0)).child(
        styles::text(theme, TextRole::Mono)
            .apply(div())
            .min_w_0()
            .overflow_hidden()
            .child(SharedString::from(row.display.clone())),
    );
    if row.is_orphan {
        title = title.child(
            div()
                .text_color(theme.color(ColorToken::Warning))
                .child("Orphan"),
        );
    }
    div()
        .size_full()
        .overflow_hidden()
        .flex()
        .flex_col()
        .justify_center()
        .px(theme.spacing(8.0))
        .when(ctx.cursor, |row| row.bg(theme.color(ColorToken::Surface)))
        .child(title)
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .child(SharedString::from(format!(
                    "Total {} | Staged {} | Stale {} · {profiles}",
                    bytes(row.total_bytes),
                    bytes(row.staged_bytes),
                    row.stale_count
                ))),
        )
        .into_any_element()
}
