//! The platform status strip and the nested-gamescope notice (YAN-904,
//! M3-12), drawn from the shell's [`NagBoard`](crate::screens::nag_board::NagBoard).
//!
//! The strip lists the platform facts the readiness probe reported, each a
//! labelled chip: a warning tone for what is missing or unavailable, a
//! success or neutral tone for what is present. The background-protection
//! fact reuses the Settings indicator. The notice is an alert with one
//! labelled Dismiss button; its dismissal is session-only. Neither has a
//! timer, polls or calls the app.

#[cfg(all(test, feature = "test-support"))]
mod tests;

use crosshook_view_model::nags::{NagId, PlatformStatus};
use crosshook_widgets::a11y::Region;
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, IconSize, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, Window,
};

use crate::screens::background_protection;
use crate::screens::nag_board::NagBoard;

/// Focus id of the platform status strip.
pub const PLATFORM_STATUS_ID: &str = "platform.status";
/// Focus id of the nested-gamescope notice.
pub const GAMESCOPE_ID: &str = "platform.gamescope";
/// Focus id of the nested-gamescope notice's Dismiss button.
pub const GAMESCOPE_DISMISS_ID: &str = "platform.gamescope.dismiss";

/// Focus id of the install fact: "Flatpak" or "Native install".
pub const PLATFORM_INSTALL_ID: &str = "platform.status.install";
/// Focus id of the Steam client fact.
pub const PLATFORM_STEAM_ID: &str = "platform.status.steam";
/// Focus id of the umu-run fact.
pub const PLATFORM_UMU_ID: &str = "platform.status.umu";
/// Focus id of the network isolation (`unshare --net`) fact.
pub const PLATFORM_UNSHARE_ID: &str = "platform.status.unshare";
/// Focus id of the Steam Deck fact, shown on a Steam Deck only.
pub const PLATFORM_DECK_ID: &str = "platform.status.deck";
/// Focus id of the inside-gamescope fact, shown inside gamescope only.
pub const PLATFORM_GAMESCOPE_ID: &str = "platform.status.gamescope";
/// Focus id of the background-protection fact (the shared indicator).
pub const PLATFORM_BACKGROUND_ID: &str = "platform.status.background";
/// Focus id of the checked-at caption, shown once the probe ran.
pub const PLATFORM_CHECKED_ID: &str = "platform.status.checked";

/// The accessible name of the status strip.
const STATUS_LABEL: &str = "Platform status";
/// The nested-gamescope notice text (Classic's launch prefix dependency gate).
pub const GAMESCOPE_TEXT: &str = "Running inside an existing gamescope session. Gamescope will be auto-skipped at launch unless the profile's Allow nested option is enabled.";
/// The accessible name of the notice's Dismiss button.
const GAMESCOPE_DISMISS_LABEL: &str = "Dismiss gamescope notice";
/// The most characters of the checked-at label.
const MAX_LABEL: usize = 80;

/// The platform status strip.
pub fn platform(
    board: &Entity<NagBoard>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let (status, checked_at) = {
        let registry = board.read(cx).registry();
        (
            registry.platform_status()?,
            registry.checked_at().map(str::to_owned),
        )
    };
    // Read-only: the strip has no control, so the layer and window go unused.
    let _ = (focus, window);
    let facts = status_facts(status, theme, cx);
    let strip = styles::tone(theme, Tone::Neutral)
        .apply(div())
        .id(PLATFORM_STATUS_ID)
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(8.0))
        .px(theme.spacing(12.0))
        .py(theme.spacing(8.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .border(theme.scaled(1.0))
        .children(facts)
        .children(checked_at.map(|at| caption(theme, format!("Checked {at}"), cx)));
    Some(observed(Region::Status.named(strip, STATUS_LABEL, cx)))
}

/// The nested-gamescope notice, until it is dismissed for this session.
pub fn gamescope(
    board: &Entity<NagBoard>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if !board.read(cx).registry().gamescope_banner() {
        return None;
    }
    let me = board.clone();
    let face = styles::button(theme, ButtonVariant::Ghost, ButtonSize::Compact)
        .apply(div().id("button-face"), true)
        .flex()
        .items_center()
        .child("Dismiss");
    let dismiss = Focusable::new(
        GAMESCOPE_DISMISS_ID,
        Zone::Content,
        A11y::new(Role::Button, GAMESCOPE_DISMISS_LABEL),
        face,
    )
    .on_activate(move |_, cx| {
        me.update(cx, |board, cx| board.dismiss(NagId::GamescopeSession, cx));
    })
    .build(focus, window, cx);
    let style = styles::tone(theme, Tone::Warning);
    let notice = style
        .apply(div())
        .id(GAMESCOPE_ID)
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(8.0))
        .px(theme.spacing(12.0))
        .py(theme.spacing(8.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .border(theme.scaled(1.0))
        .child(styles::icon(
            theme,
            Icon::TriangleAlert,
            IconSize::Sm,
            ColorToken::Warning,
        ))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .text_color(style.foreground)
                .flex_1()
                .min_w_0()
                .child(GAMESCOPE_TEXT),
        )
        .child(dismiss);
    Some(observed(Region::Alert.named(notice, GAMESCOPE_TEXT, cx)))
}

/// The facts of the strip in order, as labelled chips; the two that only
/// apply on some hosts (Steam Deck, inside gamescope) show when true only.
fn status_facts(status: PlatformStatus, theme: &Theme, cx: &App) -> Vec<AnyElement> {
    let mut facts = vec![
        chip(
            PLATFORM_INSTALL_ID,
            if status.flatpak {
                "Flatpak"
            } else {
                "Native install"
            },
            Tone::Neutral,
            theme,
            cx,
        ),
        fact(
            PLATFORM_STEAM_ID,
            "Steam client",
            "found",
            "missing",
            status.steam_client,
            theme,
            cx,
        ),
        fact(
            PLATFORM_UMU_ID,
            "umu-run",
            "available",
            "missing",
            status.umu_available,
            theme,
            cx,
        ),
        fact(
            PLATFORM_UNSHARE_ID,
            "unshare --net",
            "available",
            "unavailable",
            status.unshare_net,
            theme,
            cx,
        ),
    ];
    if status.steam_deck {
        facts.push(chip(
            PLATFORM_DECK_ID,
            "Steam Deck",
            Tone::Accent,
            theme,
            cx,
        ));
    }
    if status.gamescope {
        facts.push(chip(
            PLATFORM_GAMESCOPE_ID,
            "Inside gamescope",
            Tone::Accent,
            theme,
            cx,
        ));
    }
    // The indicator shows only the state ("Denied"), so the strip names it,
    // as the shell's notification row does.
    facts.push(
        div()
            .flex()
            .items_center()
            .gap(theme.spacing(6.0))
            .child(
                styles::text(theme, TextRole::Caption)
                    .apply(div())
                    .child("Background protection:"),
            )
            .child(background_protection::indicator(
                PLATFORM_BACKGROUND_ID,
                status.background,
                theme,
                cx,
            ))
            .into_any_element(),
    );
    facts
}

/// A fact as "<name>: <present>" in the success tone, or "<name>: <absent>"
/// in the warning tone.
fn fact(
    id: &'static str,
    name: &str,
    present: &'static str,
    absent: &'static str,
    holds: bool,
    theme: &Theme,
    cx: &App,
) -> AnyElement {
    chip(
        id,
        format!("{name}: {}", if holds { present } else { absent }),
        if holds { Tone::Success } else { Tone::Warning },
        theme,
        cx,
    )
}

/// One labelled fact: a small status chip whose accessible name is its text.
fn chip(
    id: &'static str,
    label: impl Into<String>,
    tone: Tone,
    theme: &Theme,
    cx: &App,
) -> AnyElement {
    let label = label.into();
    let chip = styles::tone(theme, tone)
        .apply(styles::text(theme, TextRole::Caption).apply(div()))
        .id(id)
        .border(theme.scaled(1.0))
        .rounded(theme.length(LengthToken::RadiusSm))
        .px(theme.spacing(8.0))
        .py(theme.spacing(2.0))
        .child(label.clone());
    observed(Region::Status.named(chip, label, cx))
}

/// The checked-at caption: "Checked <when the probe ran>".
fn caption(theme: &Theme, raw: String, cx: &App) -> AnyElement {
    let text = one_line(&raw, MAX_LABEL);
    let caption = styles::text(theme, TextRole::Caption)
        .apply(div())
        .id(PLATFORM_CHECKED_ID)
        .px(theme.spacing(4.0))
        .child(text.clone());
    observed(Region::Status.named(caption, text, cx))
}

/// Makes a status region observable by headless tests, so its role and
/// accessible name can be queried.
fn observed(region: gpui::Stateful<gpui::Div>) -> AnyElement {
    #[cfg(any(test, feature = "test-support"))]
    let region = {
        use gpui_kit::TestSupportExt as _;
        region.test_support()
    };
    region.into_any_element()
}
