//! The header: the provider picker (Classic `ProviderPicker.tsx`, "All" plus one chip per
//! provider with its checksum badge) and the install roots (Classic `InstallRootBadge.tsx`).
//!
//! Only backend-resolved roots are listed and pickable; read-only roots are disabled. There is
//! no free-form root: the service accepts only the roots it resolved.

use crosshook_view_model::proton_manager::migration::MigrationIntent;
use crosshook_view_model::proton_manager::ProtonManagerIntent;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, IntoElement as _,
    ParentElement as _, Styled as _, Window,
};

use super::controls::{button, chip, pill};
use super::ProtonManagerScreen;

/// Focus id of the "All providers" chip: the route's default focus.
pub const ALL_PROVIDERS_ID: &str = "proton-manager.provider.all";

/// Focus id of a provider chip.
pub fn provider_id(provider: &str) -> String {
    format!("proton-manager.provider.{provider}")
}

/// Focus id of an install-root chip (by position: paths are not ids).
pub fn root_id(index: usize) -> String {
    format!("proton-manager.root.{index}")
}

/// Focus id of the "Fix profile Proton paths" button (opens the migration review).
pub const MIGRATION_ID: &str = "proton-manager.migration";

/// Root paths longer than this are shortened in the middle (Classic `truncatePath`).
const PATH_CHARS: usize = 48;

pub(super) fn build(
    screen: &Entity<ProtonManagerScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (providers, selected, roots, effective, default) = {
        let vm = &screen.read(cx).vm;
        (
            vm.providers().to_vec(),
            vm.selected_provider().map(str::to_owned),
            vm.roots().to_vec(),
            vm.effective_root().map(|root| root.path.clone()),
            vm.default_root().map(|root| root.path.clone()),
        )
    };

    let mut provider_chips = Vec::new();
    if !providers.is_empty() {
        let target = screen.clone();
        provider_chips.push(
            chip(
                theme,
                ALL_PROVIDERS_ID,
                "All providers",
                selected.is_none(),
                false,
                vec!["All".into_any_element()],
            )
            .on_activate(move |_, cx| {
                target.update(cx, |s, cx| {
                    s.send(ProtonManagerIntent::SelectProvider(None), cx);
                });
            })
            .build(focus, window, cx),
        );
    }
    for provider in providers {
        let target = screen.clone();
        let id = provider.id.clone();
        let pressed = selected.as_deref() == Some(id.as_str());
        let mut content = vec![
            div()
                .child(provider.display_name.clone())
                .into_any_element(),
            pill(theme, Tone::Neutral, provider.checksum.label()).into_any_element(),
        ];
        if !provider.supports_install {
            content.push(pill(theme, Tone::Warning, "catalog-only").into_any_element());
        }
        provider_chips.push(
            chip(
                theme,
                provider_id(&id),
                provider.display_name,
                pressed,
                false,
                content,
            )
            .on_activate(move |_, cx| {
                let id = id.clone();
                target.update(cx, |s, cx| {
                    s.send(ProtonManagerIntent::SelectProvider(Some(id)), cx);
                });
            })
            .build(focus, window, cx),
        );
    }

    let mut root_chips = Vec::new();
    for (index, root) in roots.into_iter().enumerate() {
        let target = screen.clone();
        let path = root.path.clone();
        let is_default = default.as_deref() == Some(root.path.as_str());
        let content = vec![
            div().child(root.kind.label()).into_any_element(),
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(shorten(&root.display))
                .into_any_element(),
            pill(
                theme,
                if root.writable {
                    Tone::Success
                } else {
                    Tone::Neutral
                },
                if root.writable {
                    "writable"
                } else {
                    "read-only"
                },
            )
            .into_any_element(),
        ];
        let mut content = content;
        if is_default {
            content.push(pill(theme, Tone::Accent, "Default").into_any_element());
        }
        let name = format!(
            "{} install root {}, {}{}",
            root.kind.label(),
            root.display,
            if root.writable {
                "writable"
            } else {
                "read-only"
            },
            if is_default { ", default" } else { "" }
        );
        root_chips.push(
            chip(
                theme,
                root_id(index),
                name,
                effective.as_deref() == Some(root.path.as_str()),
                !root.writable,
                content,
            )
            .on_activate(move |_, cx| {
                let path = path.clone();
                target.update(cx, |s, cx| {
                    s.send(ProtonManagerIntent::SelectRoot(path), cx);
                });
            })
            .build(focus, window, cx),
        );
    }

    let target = screen.clone();
    let review = button(
        theme,
        MIGRATION_ID,
        "Fix profile Proton paths…",
        ButtonVariant::Secondary,
        false,
    )
    .on_activate(move |_, cx| {
        target.update(cx, |s, cx| {
            s.send(ProtonManagerIntent::Migration(MigrationIntent::Open), cx);
        });
    })
    .build(focus, window, cx);

    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .child(div().flex().child(review))
        .when(!provider_chips.is_empty(), |el| {
            el.child(group(theme, "Provider", provider_chips))
        })
        .when(!root_chips.is_empty(), |el| {
            el.child(group(theme, "Install root", root_chips))
        })
        .into_any_element()
}

fn group(theme: &Theme, legend: &str, chips: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .child(
            styles::text(theme, TextRole::Eyebrow)
                .apply(div())
                .child(legend.to_owned()),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(8.0))
                .children(chips),
        )
        .into_any_element()
}

/// `path` shortened in the middle to [`PATH_CHARS`] characters.
fn shorten(path: &str) -> String {
    let chars: Vec<char> = path.chars().collect();
    if chars.len() <= PATH_CHARS {
        return path.to_owned();
    }
    let head: String = chars[..20].iter().collect();
    let tail: String = chars[chars.len() - 24..].iter().collect();
    format!("{head}…{tail}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn long_paths_keep_their_head_and_tail() {
        let path = format!("/home/user/{}/compatibilitytools.d", "x".repeat(60));
        let short = super::shorten(&path);
        assert_eq!(short.chars().count(), 45);
        assert!(short.starts_with("/home/user/") && short.ends_with("compatibilitytools.d"));
        assert_eq!(super::shorten("/short"), "/short");
    }
}
