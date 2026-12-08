//! The Proton tab's Available versions: the release count, then every release of the source in
//! a virtualized list (one focus stop: arrows move, Enter installs the cursor row; each row's
//! button does the same for the pointer).

use std::rc::Rc;

use crosshook_view_model::compatibility::proton::ProtonVersionsIntent as Intent;
use crosshook_view_model::proton_manager::VersionKey;
use crosshook_widgets::a11y::with_disabled;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::parts::{observed, status_line};
use crosshook_widgets::r#virtual::{ItemContext, VirtualList};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::view::{send, LIST_ID, NAME_MAX};
use super::ProtonVersionsPanel;
use crate::screens::proton_manager::{AVAILABLE_HEIGHT, ROW_HEIGHT};

/// One drawn release, read once per frame.
#[derive(Clone)]
struct Row {
    key: VersionKey,
    tag: String,
    size: Option<String>,
    installed: bool,
    installing: Option<String>,
}

/// The release count, then the release list or its empty line.
pub(super) fn available_body(
    screen: &Entity<ProtonVersionsPanel>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (rows, meta, empty, can_install, state) = {
        let view = screen.read(cx);
        let vm = &view.vm;
        let rows: Vec<Row> = vm
            .versions()
            .into_iter()
            .map(|row| Row {
                key: row.version.key.clone(),
                tag: one_line(&row.version.key.version, NAME_MAX),
                size: row.version.asset_size.map(asset_size),
                installed: row.installed,
                installing: row.installing,
            })
            .collect();
        (
            Rc::new(rows),
            vm.available_meta(),
            vm.empty_line(),
            vm.can_install(),
            view.versions.clone(),
        )
    };
    state.set_count(rows.len());
    state.set_row_height(theme.scaled(ROW_HEIGHT));
    let meta = status_line(theme, "compatibility.proton.meta", &meta, cx);
    let body = if rows.is_empty() {
        match empty {
            Some(text) => status_line(theme, "compatibility.proton.empty", text, cx),
            None => div().into_any_element(),
        }
    } else {
        let render = {
            let (screen, theme, rows) = (screen.clone(), theme.clone(), rows.clone());
            move |ctx: ItemContext, _: &mut Window, cx: &mut App| -> AnyElement {
                match rows.get(ctx.index) {
                    Some(row) => item(&screen, &theme, row, &ctx, rows.len(), can_install, cx),
                    None => div().into_any_element(),
                }
            }
        };
        let activate = {
            let (screen, rows) = (screen.clone(), rows.clone());
            move |index: usize, _: &mut Window, cx: &mut App| {
                if let Some(row) = rows.get(index).filter(|row| can_install && !row.installed) {
                    send(&screen, Intent::Install(row.key.clone()), cx);
                }
            }
        };
        let list = VirtualList::new(LIST_ID, "Available Proton versions", &state, render)
            .on_activate(activate)
            .build(focus, window, cx);
        div()
            .h(theme.scaled(AVAILABLE_HEIGHT))
            .child(list)
            .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .child(meta)
        .child(body)
        .into_any_element()
}

fn item(
    screen: &Entity<ProtonVersionsPanel>,
    theme: &Theme,
    row: &Row,
    ctx: &ItemContext,
    count: usize,
    can_install: bool,
    cx: &App,
) -> AnyElement {
    let action: AnyElement = if row.installed {
        styles::text(theme, TextRole::Muted)
            .apply(div())
            .flex_none()
            .child("Installed")
            .into_any_element()
    } else {
        let label = row.installing.clone().unwrap_or_else(|| "Install".into());
        let enabled = can_install && row.installing.is_none();
        let (target, key) = (screen.clone(), row.key.clone());
        let install = styles::button(theme, ButtonVariant::Primary, ButtonSize::Compact)
            .apply(
                div().id(gpui::ElementId::NamedInteger(
                    "compatibility.proton.install".into(),
                    ctx.index as u64,
                )),
                enabled,
            )
            .role(gpui::Role::Button)
            .aria_label(format!("{label} {}", row.tag))
            .flex_none()
            .flex()
            .items_center()
            .when(!enabled, |el| el.opacity(0.5))
            .when(enabled, |el| {
                el.on_click(move |_, _, cx| {
                    send(&target, Intent::Install(key.clone()), cx);
                    cx.stop_propagation();
                })
            })
            .child(label);
        observed(with_disabled(install, !enabled))
    };
    let state = if row.installed {
        "Installed".to_owned()
    } else {
        row.installing.clone().unwrap_or_else(|| "Install".into())
    };
    let name = match &row.size {
        Some(size) => format!("{}, {size}, {state}", row.tag),
        None => format!("{}, {state}", row.tag),
    };
    let info = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .truncate()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(row.tag.clone()),
        )
        .children(row.size.clone().map(|size| {
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(size)
        }));
    let element = div()
        .id(gpui::ElementId::NamedInteger(
            "compatibility.proton.version".into(),
            ctx.index as u64,
        ))
        .size_full()
        .py(theme.spacing(4.0))
        .role(gpui::Role::ListItem)
        .aria_label(name.clone())
        .aria_position_in_set(ctx.index + 1)
        .aria_size_of_set(count)
        .when(
            ctx.focused,
            gpui::StatefulInteractiveElement::aria_active_descendant,
        )
        .debug_selector(move || format!("version:{name}"))
        .child(
            div()
                .size_full()
                .flex()
                .items_center()
                .gap(theme.spacing(12.0))
                .px(theme.spacing(12.0))
                .rounded(theme.length(LengthToken::RadiusMd))
                .bg(theme.color(ColorToken::Surface))
                .border(theme.scaled(1.0))
                .border_color(theme.color(if ctx.focused {
                    ColorToken::Accent
                } else {
                    ColorToken::BorderMuted
                }))
                .child(info)
                .child(action),
        );
    let _ = cx;
    observed(element)
}

/// Classic's `formatAssetSize`: whole mebibytes.
fn asset_size(bytes: u64) -> String {
    format!("{} MB", (bytes + (1 << 19)) >> 20)
}
