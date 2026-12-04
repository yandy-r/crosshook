//! The toolbar (Classic `LibraryToolbar.tsx`): search, sort chips, filter chips with the
//! Currently Playing badge, the grid/list toggle and the trailing actions.

use crosshook_view_model::library::{LibraryFilter, LibraryIntent, LibrarySort, LibraryViewMode};
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::ime::guard_composition;
use crosshook_widgets::overlay::{Overlays, Tooltip};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, Focusable as _,
    InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Toggled, Window,
};
use gpui_component::input::Input;

use super::{AddGameFn, LibraryScreen};

/// The search field's accessible name.
const SEARCH_LABEL: &str = "Search games";

/// Focus ids, also the element ids tests drive.
pub const SEARCH_ID: &str = "library.search";
pub const ADD_GAME_ID: &str = "library.add-game";
pub const IMPORT_STEAM_ID: &str = "library.import-steam";

/// Tooltip on controls whose feature is not ported yet.
pub(super) const NOT_PORTED: &str = "Not in the native preview yet: use the Classic UI";
/// Tooltip on the Favorites chip without a metadata store.
pub const FAVORITES_UNAVAILABLE: &str =
    "Favorites need the metadata database, which is unavailable";

const SORTS: [(LibrarySort, &str, &str); 2] = [
    (LibrarySort::Recent, "Recent", "library.sort.recent"),
    (LibrarySort::Name, "Name", "library.sort.name"),
];

const FILTERS: [(LibraryFilter, &str, &str); 4] = [
    (LibraryFilter::All, "All", "library.filter.all"),
    (
        LibraryFilter::Favorites,
        "Favorites",
        "library.filter.favorites",
    ),
    (
        LibraryFilter::Installed,
        "Installed",
        "library.filter.installed",
    ),
    (
        LibraryFilter::CurrentlyRunning,
        "Running",
        "library.filter.running",
    ),
];

const VIEWS: [(LibraryViewMode, Icon, &str, &str); 2] = [
    (
        LibraryViewMode::Grid,
        Icon::LayoutGrid,
        "Grid view",
        "library.view.grid",
    ),
    (
        LibraryViewMode::List,
        Icon::List,
        "List view",
        "library.view.list",
    ),
];

/// Builds the toolbar row.
pub(super) fn build(
    screen: &Entity<LibraryScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (sort, filter, mode, playing, favorites, overlays, search, add_game) = {
        let s = screen.read(cx);
        (
            s.vm.sort(),
            s.vm.filter(),
            s.vm.view_mode(),
            s.vm.currently_playing_count(),
            s.vm.favorites_available(),
            s.overlays.clone(),
            s.search.clone(),
            s.add_game.clone(),
        )
    };

    let handle = search.read(cx).focus_handle(cx);
    let field = styles::input(theme)
        .apply(div())
        .flex()
        .items_center()
        .w(theme.scaled(260.0))
        .child(
            div().flex_1().child(
                Input::new(&search)
                    .appearance(false)
                    .aria_label(SEARCH_LABEL),
            ),
        );
    let field = guard_composition(field, &search);
    #[cfg(any(test, feature = "test-support"))]
    crosshook_widgets::a11y::snapshot::record_text_input(
        &SEARCH_ID.into(),
        SEARCH_LABEL,
        Some(search.read(cx).value().to_string()),
        false,
        handle.contains_focused(window, cx),
        cx,
    );
    // The Kit input is the one entry node (M2-14, YAN-2804); this wrapper only adds the ring.
    let field = Focusable::new(
        SEARCH_ID,
        Zone::Content,
        A11y::new(Role::TextInput, SEARCH_LABEL),
        field,
    )
    .presentational()
    .handle(handle)
    .build(focus, window, cx);

    let mut sorts = Vec::new();
    for (value, label, id) in SORTS {
        let target = screen.clone();
        let chip = chip(theme, id, label.into(), sort == value, None).on_activate(move |_, cx| {
            target.update(cx, |s, cx| s.send(LibraryIntent::SetSort(value), cx));
        });
        sorts.push(chip.build(focus, window, cx));
    }

    let mut filters = Vec::new();
    for (value, label, id) in FILTERS {
        let badge = (value == LibraryFilter::CurrentlyRunning && playing > 0).then_some(playing);
        let disabled = value == LibraryFilter::Favorites && !favorites;
        let target = screen.clone();
        let element = chip(theme, id, label.into(), filter == value, badge)
            .disabled(disabled)
            .on_activate(move |_, cx| {
                target.update(cx, |s, cx| s.send(LibraryIntent::SetFilter(value), cx));
            })
            .build(focus, window, cx);
        filters.push(if disabled {
            Tooltip::new(format!("{id}.tooltip"), FAVORITES_UNAVAILABLE).wrap(&overlays, element)
        } else {
            element
        });
    }

    let mut views = Vec::new();
    for (value, icon, label, id) in VIEWS {
        let target = screen.clone();
        let pressed = mode == value;
        let face = toggle_face(theme, pressed)
            .size(theme.length(crosshook_widgets::theme::LengthToken::TouchTargetMin))
            .justify_center()
            .child(styles::icon(
                theme,
                icon,
                IconSize::Md,
                if pressed {
                    ColorToken::Text
                } else {
                    ColorToken::TextMuted
                },
            ));
        let control = Focusable::new(id, Zone::Content, A11y::new(Role::Button, label), face)
            .aria(move |el| el.aria_toggled(toggled(pressed)))
            .on_activate(move |_, cx| {
                target.update(cx, |s, cx| s.send(LibraryIntent::SetViewMode(value), cx));
            });
        views.push(control.build(focus, window, cx));
    }

    let trailing = [
        (
            IMPORT_STEAM_ID,
            "Import from Steam",
            ButtonVariant::Secondary,
            None,
        ),
        (ADD_GAME_ID, "Add game", ButtonVariant::Primary, add_game),
    ]
    .map(|(id, label, variant, action)| {
        entry_button(
            id, label, variant, action, &overlays, theme, focus, window, cx,
        )
    });

    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(12.0))
        .child(field)
        .child(group(theme, sorts))
        .child(group(theme, filters))
        .child(group(theme, views))
        .child(
            div()
                .ml_auto()
                .flex()
                .gap(theme.spacing(8.0))
                .children(trailing),
        )
        .into_any_element()
}

/// One of the Library's entry buttons, in the toolbar and in the empty library. With an
/// `action` it runs it (Add game opens the wizard); without, it is a disabled seam for a
/// feature that is not ported yet (Import from Steam), with the tooltip saying so.
#[allow(clippy::too_many_arguments)]
pub(super) fn entry_button(
    id: &'static str,
    label: &'static str,
    variant: ButtonVariant,
    action: Option<AddGameFn>,
    overlays: &Overlays,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let live = action.is_some();
    let face = styles::button(theme, variant, ButtonSize::Regular)
        .apply(div())
        .flex()
        .items_center()
        .when(!live, |face| face.opacity(0.5))
        .child(label);
    let mut control =
        Focusable::new(id, Zone::Content, A11y::new(Role::Button, label), face).disabled(!live);
    if let Some(action) = action {
        control = control.on_activate(move |window, cx| action(window, cx));
    }
    let control = control.build(focus, window, cx);
    if live {
        control
    } else {
        Tooltip::new(format!("{id}.tooltip"), NOT_PORTED).wrap(overlays, control)
    }
}

fn group(theme: &Theme, children: Vec<AnyElement>) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(theme.spacing(4.0))
        .children(children)
}

fn toggled(on: bool) -> Toggled {
    if on {
        Toggled::True
    } else {
        Toggled::False
    }
}

/// The face of a pressable chip or toggle: accent-tinted while pressed.
fn toggle_face(theme: &Theme, pressed: bool) -> gpui::Div {
    let base = div()
        .flex()
        .items_center()
        .rounded(theme.length(crosshook_widgets::theme::LengthToken::RadiusMd))
        .border(theme.scaled(1.0));
    if pressed {
        base.bg(theme.color(ColorToken::AccentSoft))
            .border_color(theme.color(ColorToken::Accent))
            .text_color(theme.color(ColorToken::Text))
    } else {
        base.bg(theme.color(ColorToken::Surface1))
            .border_color(theme.color(ColorToken::BorderMuted))
            .text_color(theme.color(ColorToken::TextMuted))
    }
}

/// A sort or filter chip (`aria-pressed` in Classic), with an optional count badge.
fn chip(
    theme: &Theme,
    id: &'static str,
    label: SharedString,
    pressed: bool,
    badge: Option<usize>,
) -> Focusable {
    let text = styles::text(theme, TextRole::Body);
    let face = toggle_face(theme, pressed)
        .min_h(theme.length(crosshook_widgets::theme::LengthToken::TouchTargetMin))
        .px(theme.spacing(14.0))
        .gap(theme.spacing(6.0))
        .text_size(text.size)
        .child(label.clone())
        .when_some(badge, |el, count| {
            el.child(
                div()
                    .id(SharedString::from(format!("{id}.badge")))
                    .px(theme.spacing(6.0))
                    .rounded_full()
                    .bg(theme.color(ColorToken::Accent))
                    .text_color(theme.color(ColorToken::OnAccentStrong))
                    .text_size(theme.scaled(11.0))
                    .child(count.to_string()),
            )
        });
    let name = match badge {
        Some(count) => format!("{label} ({count} running)"),
        None => label.to_string(),
    };
    Focusable::new(id, Zone::Content, A11y::new(Role::Button, name), face)
        .aria(move |el| el.aria_toggled(toggled(pressed)))
}
