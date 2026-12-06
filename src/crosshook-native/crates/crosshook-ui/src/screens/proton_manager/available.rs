//! The available releases (Classic `AvailableVersionsSection.tsx` and `VersionRow.tsx`): a
//! virtualized list, newest first, of catalog rows not installed yet.
//!
//! The list is one focus stop: arrows move the cursor, Enter (A on a controller) installs the
//! cursor row; the row's Install button does the same for the pointer. An install only ever
//! names a catalog row.

use std::rc::Rc;

use crosshook_view_model::proton_manager::{CatalogVersion, ProtonManagerIntent};
use crosshook_widgets::a11y::{with_disabled, Region};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::r#virtual::{ItemContext, VirtualList};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::controls::{button, muted, pill, release_caption, section};
use super::{ProtonManagerScreen, AVAILABLE_HEIGHT, ROW_HEIGHT};

/// Focus id of the list.
pub const LIST_ID: &str = "proton-manager.available";
/// Focus id of the section's Refresh catalog button.
pub const REFRESH_CATALOG_ID: &str = "proton-manager.available.refresh";
/// Focus id of the empty state's Retry button.
pub const EMPTY_RETRY_ID: &str = "proton-manager.available.retry";

/// One drawn row's state, read once per frame.
#[derive(Clone)]
struct Row {
    version: CatalogVersion,
    provider_name: String,
    installing: bool,
    installable: bool,
}

pub(super) fn build(
    screen: &Entity<ProtonManagerScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (rows, loading, offline, can_install, state, locale) = {
        let s = screen.read(cx);
        let vm = &s.vm;
        let can_install = vm.can_install();
        let rows: Vec<Row> = vm
            .available()
            .into_iter()
            .map(|version| Row {
                provider_name: vm
                    .providers()
                    .iter()
                    .find(|p| p.id == version.key.provider)
                    .map_or_else(|| version.key.provider.clone(), |p| p.display_name.clone()),
                installing: vm.is_installing(&version.key),
                installable: can_install && vm.provider_installs(&version.key.provider),
                version: version.clone(),
            })
            .collect();
        (
            Rc::new(rows),
            vm.catalog_loading(),
            vm.offline(),
            can_install,
            s.available.clone(),
            s.locale.clone(),
        )
    };
    state.set_count(rows.len());
    state.set_row_height(theme.scaled(ROW_HEIGHT));

    let target = screen.clone();
    let refresh = button(
        theme,
        REFRESH_CATALOG_ID,
        if loading {
            "Refreshing…"
        } else {
            "Refresh catalog"
        },
        ButtonVariant::Ghost,
        loading,
    )
    .on_activate(move |_, cx| {
        target.update(cx, |s, cx| s.send(ProtonManagerIntent::RefreshCatalog, cx));
    })
    .build(focus, window, cx);

    let body = if rows.is_empty() {
        empty(screen, theme, loading, offline, focus, window, cx)
    } else {
        let render = {
            let (screen, theme, rows) = (screen.clone(), theme.clone(), rows.clone());
            move |ctx: ItemContext, _: &mut Window, cx: &mut App| -> AnyElement {
                match rows.get(ctx.index) {
                    Some(row) => item(&screen, &theme, &locale, row, &ctx, rows.len(), cx),
                    None => div().into_any_element(),
                }
            }
        };
        let activate = {
            let (screen, rows) = (screen.clone(), rows.clone());
            move |index: usize, _: &mut Window, cx: &mut App| {
                if let Some(row) = rows.get(index).filter(|row| row.installable) {
                    let key = row.version.key.clone();
                    screen.update(cx, |s, cx| s.send(ProtonManagerIntent::Install(key), cx));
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
    let hint = (!can_install && !rows.is_empty()).then(|| {
        let text = "Install actions are disabled (see the notice above).";
        let message = Region::Status.named(div().id("proton-manager.install-disabled"), text, cx);
        styles::text(theme, TextRole::Muted)
            .apply(message)
            .py(theme.spacing(8.0))
            .child(text)
    });
    let body = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .children(hint)
        .child(body)
        .into_any_element();
    section(
        theme,
        "Available versions",
        Some(rows.len()),
        vec![refresh],
        body,
    )
}

fn item(
    screen: &Entity<ProtonManagerScreen>,
    theme: &Theme,
    locale: &crate::format::FormatLocale,
    row: &Row,
    ctx: &ItemContext,
    count: usize,
    cx: &App,
) -> AnyElement {
    let caption = release_caption(
        locale,
        row.version.published_at.as_deref(),
        row.version.asset_size,
    );
    let tag = row.version.key.version.clone();
    let action_label = if row.installing {
        "Installing…"
    } else {
        "Install"
    };
    let label = format!(
        "{tag}, {}{}, {action_label}{}",
        row.provider_name,
        caption
            .as_deref()
            .map(|c| format!(", {c}"))
            .unwrap_or_default(),
        if row.installable || row.installing {
            ""
        } else {
            " (unavailable)"
        },
    );
    let enabled = row.installable && !row.installing;
    let target = screen.clone();
    let key = row.version.key.clone();
    #[cfg(any(test, feature = "test-support"))]
    let item_key = format!("{LIST_ID}.item.{}", ctx.index);
    let install_id =
        gpui::ElementId::NamedInteger("proton-manager.install".into(), ctx.index as u64);
    let install = styles::button(theme, ButtonVariant::Secondary, ButtonSize::Compact)
        .apply(div().id(install_id), enabled)
        .role(gpui::Role::Button)
        .aria_label(format!("{action_label} {tag}"))
        .flex_none()
        .flex()
        .items_center()
        .when(!enabled, |el| el.opacity(0.5))
        .when(enabled, |el| {
            el.on_click(move |_, _, cx| {
                let key = key.clone();
                target.update(cx, |s, cx| s.send(ProtonManagerIntent::Install(key), cx));
                cx.stop_propagation();
            })
        })
        .child(action_label);
    let install = with_disabled(install, !enabled);
    #[cfg(any(test, feature = "test-support"))]
    crosshook_widgets::a11y::snapshot::record_element_state(
        format!("{item_key}.install"),
        Some(item_key.clone()),
        &install,
        !enabled,
        false,
        cx,
    );
    let info = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(
                    styles::text(theme, TextRole::Body)
                        .apply(div())
                        .truncate()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(tag),
                )
                .child(
                    styles::text(theme, TextRole::Muted)
                        .apply(div())
                        .child(row.provider_name.clone()),
                )
                .child(pill(theme, Tone::Neutral, "Available")),
        )
        .children(caption.map(|caption| {
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .child(caption)
        }));
    let element = div()
        .id(gpui::ElementId::NamedInteger(
            "proton-manager.available.item".into(),
            ctx.index as u64,
        ))
        .size_full()
        .py(theme.spacing(4.0))
        .role(gpui::Role::ListItem)
        .aria_label(label)
        .aria_position_in_set(ctx.index + 1)
        .aria_size_of_set(count)
        .when(
            ctx.focused,
            gpui::StatefulInteractiveElement::aria_active_descendant,
        )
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
                .child(install),
        );
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = cx;
    #[cfg(any(test, feature = "test-support"))]
    crosshook_widgets::a11y::snapshot::record_element(
        item_key,
        Some(LIST_ID.to_owned()),
        &element,
        ctx.focused,
        cx,
    );
    element.into_any_element()
}

fn empty(
    screen: &Entity<ProtonManagerScreen>,
    theme: &Theme,
    loading: bool,
    offline: bool,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    if loading {
        return muted(theme, "Loading catalog…");
    }
    if !offline {
        return muted(theme, "No versions to install for this provider.");
    }
    let target = screen.clone();
    let retry = button(
        theme,
        EMPTY_RETRY_ID,
        "Retry",
        ButtonVariant::Secondary,
        false,
    )
    .on_activate(move |_, cx| {
        target.update(cx, |s, cx| s.send(ProtonManagerIntent::RefreshCatalog, cx));
    })
    .build(focus, window, cx);
    div()
        .flex()
        .items_center()
        .gap(theme.spacing(12.0))
        .child(muted(
            theme,
            "The catalog could not be fetched and nothing is cached yet.",
        ))
        .child(retry)
        .into_any_element()
}
