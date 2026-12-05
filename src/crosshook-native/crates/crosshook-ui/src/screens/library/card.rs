//! What grid cards and list rows share: the cover (art, loading placeholder or initials), the
//! favorite heart, the action buttons and their handlers.

use crosshook_view_model::library::{LibraryIntent, LibraryViewMode, ProfileCard};
use crosshook_view_model::profile::editor::ArtKind;
use crosshook_widgets::icons::Icon;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, IconSize};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Div, ElementId, Entity,
    InteractiveElement as _, IntoElement as _, MouseButton, ParentElement as _, SharedString,
    Stateful, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::{DetailTab, LibraryScreen};
use crate::media::{
    cover_placeholder, paint_cover, CoverArt, CoverKey, CoverState, PlaceholderMotion, TextureSize,
};

/// The name a card shows: the trimmed game name, else the profile name (Classic
/// `gameName || name`). Hero's title follows the same rule, so route announcements match it.
pub(crate) fn display_name(card: &ProfileCard) -> &str {
    let game = card.game_name.trim();
    if game.is_empty() {
        &card.name
    } else {
        game
    }
}

pub(super) fn item_key(index: usize) -> String {
    format!("library.card.{index}")
}

/// The two-letter fallback when a card has no art (Classic `getInitials`).
pub(super) fn initials(card: &ProfileCard) -> String {
    display_name(card)
        .chars()
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

/// The art key for `card` in `mode` at `size`: grid cards draw the 2:3
/// portrait and list rows the landscape cover, as Classic's `LibraryCard` and
/// `LibraryListRow`. The kind's custom art wins and needs no app ID.
pub(super) fn cover_key(
    card: &ProfileCard,
    mode: LibraryViewMode,
    size: TextureSize,
) -> Option<CoverKey> {
    let (custom, kind) = match mode {
        LibraryViewMode::Grid => (card.custom_portrait_art_path.as_deref(), ArtKind::Portrait),
        LibraryViewMode::List => (card.custom_cover_art_path.as_deref(), ArtKind::Cover),
    };
    CoverKey::for_art(&card.steam_app_id, custom, kind, size)
}

/// What one card or row draws, read from the screen before drawing.
pub(super) struct Tile {
    pub index: usize,
    pub card: ProfileCard,
    pub selected: bool,
    /// `None` when the profile has no art id: initials, no request.
    pub cover: Option<CoverState>,
    /// The key `cover` was read under, and the cache holding it: painting a
    /// ready cover frees its CPU-side pixels there.
    pub cover_key: Option<CoverKey>,
    pub covers: Entity<CoverArt>,
    pub favorites_available: bool,
}

impl Tile {
    /// Reads tile `index` of the screen in `mode` (and touches its art in the cache).
    pub(super) fn read(
        screen: &Entity<LibraryScreen>,
        index: usize,
        mode: LibraryViewMode,
        size: TextureSize,
        cx: &mut App,
    ) -> Option<Self> {
        let (card, selected, favorites_available, covers) = {
            let s = screen.read(cx);
            let card = s.vm.visible_at(index)?.clone();
            let selected =
                s.vm.selected()
                    .is_some_and(|picked| picked.name == card.name);
            (card, selected, s.vm.favorites_available(), s.covers.clone())
        };
        let key = cover_key(&card, mode, size);
        let cover = key
            .as_ref()
            .map(|key| covers.update(cx, |c, _| c.state(key)));
        Some(Self {
            index,
            card,
            selected,
            cover,
            cover_key: key,
            covers,
            favorites_available,
        })
    }
}

/// The cover area, filling its parent: the art, the loading placeholder, or the initials.
pub(super) fn cover(theme: &Theme, tile: &Tile, cx: &App, initials_size: f32) -> AnyElement {
    let id = ElementId::NamedInteger("library.cover".into(), tile.index as u64);
    match (&tile.cover, &tile.cover_key) {
        (Some(CoverState::Ready(cover)), Some(key)) => {
            paint_cover(tile.covers.clone(), key.clone(), cover.clone()).into_any_element()
        }
        (Some(state @ CoverState::Loading), _) => {
            cover_placeholder(id, PlaceholderMotion::for_state(state, theme, cx), theme)
        }
        _ => div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.color(ColorToken::Surface1))
            .text_color(theme.color(ColorToken::TextMuted))
            .text_size(theme.scaled(initials_size))
            .font_weight(gpui::FontWeight::BOLD)
            .child(initials(&tile.card))
            .into_any_element(),
    }
}

/// Whether the tile shows art (Classic `hasMedia`): the title is drawn only without it.
pub(super) fn has_media(tile: &Tile) -> bool {
    matches!(tile.cover, Some(CoverState::Ready(_)))
}

/// A clickable control inside a card. Its press never reaches the card (no selection change),
/// as Classic's `stopPropagation`.
pub(super) fn control(
    id: ElementId,
    tile: &Tile,
    action: &str,
    label: impl Into<SharedString>,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let accessibility_id = format!("{}.{}", item_key(tile.index), action);
    let element = div()
        .id(id)
        .accessibility_id(accessibility_id.clone())
        .cursor_pointer()
        .role(gpui::Role::Button)
        .aria_label(label.into())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            on_click(window, cx);
        });
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = cx;
    #[cfg(any(test, feature = "test-support"))]
    crosshook_widgets::a11y::snapshot::record_element(
        accessibility_id,
        Some(item_key(tile.index)),
        &element,
        false,
        cx,
    );
    element
}

/// An icon button on a card or row.
pub(super) fn icon_button(
    theme: &Theme,
    id: ElementId,
    tile: &Tile,
    action: &str,
    icon: Icon,
    label: impl Into<SharedString>,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let size = theme.scaled(32.0);
    control(id, tile, action, label, on_click, cx)
        .size(size)
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme.length(LengthToken::RadiusMd))
        .border(theme.scaled(1.0))
        .border_color(theme.color(ColorToken::LibraryCardBtnBorder))
        .bg(theme.color(ColorToken::LibraryCardBtnBg))
        .hover(|el| el.bg(theme.color(ColorToken::LibraryCardBtnBgHover)))
        .child(styles::icon(theme, icon, IconSize::Sm, ColorToken::Text))
}

/// The Launch button. Launching itself is the Hero Detail launch tab (M2-03 / M2-07).
pub(super) fn launch_button(
    theme: &Theme,
    screen: &Entity<LibraryScreen>,
    tile: &Tile,
    cx: &App,
) -> Stateful<Div> {
    let name = display_name(&tile.card).to_owned();
    let on_click = open(screen, &tile.card.name, DetailTab::LaunchOptions);
    let primary = styles::button(theme, ButtonVariant::Primary, ButtonSize::Compact);
    let face = control(
        ElementId::NamedInteger("library.launch".into(), tile.index as u64),
        tile,
        "launch",
        format!("Launch {name}"),
        on_click,
        cx,
    );
    primary
        .apply_hover(face)
        .h(theme.scaled(32.0))
        .px(theme.spacing(14.0))
        .flex()
        .items_center()
        .rounded(theme.length(LengthToken::RadiusMd))
        .bg(primary.background)
        .text_color(primary.foreground)
        .text_size(theme.scaled(13.0))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child("Launch")
}

/// The favorite toggle (filled heart when favorite). Inert without a metadata store.
pub(super) fn heart(
    theme: &Theme,
    screen: &Entity<LibraryScreen>,
    tile: &Tile,
    cx: &App,
) -> Stateful<Div> {
    let id = ElementId::NamedInteger("library.favorite".into(), tile.index as u64);
    let favorite = tile.card.is_favorite;
    let label = if favorite {
        format!("Unfavorite {}", display_name(&tile.card))
    } else {
        format!("Favorite {}", display_name(&tile.card))
    };
    let icon = if favorite {
        Icon::HeartFilled
    } else {
        Icon::Heart
    };
    let enabled = tile.favorites_available;
    let target = screen.clone();
    let name = tile.card.name.clone();
    let element = icon_button(
        theme,
        id,
        tile,
        "favorite",
        icon,
        label,
        move |_, cx| {
            if enabled {
                let name = name.clone();
                target.update(cx, |s, cx| s.send(LibraryIntent::ToggleFavorite(name), cx));
            }
        },
        cx,
    )
    .aria_toggled(if favorite {
        gpui::Toggled::True
    } else {
        gpui::Toggled::False
    })
    .when(!enabled, |el| el.opacity(0.5).cursor_default())
    // Without a metadata store the button does nothing; screen readers hear it as unavailable.
    .map(|el| crosshook_widgets::a11y::with_disabled(el, !enabled));
    // Re-record with the toggled and disabled states set above.
    #[cfg(any(test, feature = "test-support"))]
    crosshook_widgets::a11y::snapshot::record_element_state(
        format!("{}.favorite", item_key(tile.index)),
        Some(item_key(tile.index)),
        &element,
        !enabled,
        false,
        cx,
    );
    element
}

/// The details and edit buttons.
pub(super) fn details_button(
    theme: &Theme,
    screen: &Entity<LibraryScreen>,
    tile: &Tile,
    cx: &App,
) -> Stateful<Div> {
    icon_button(
        theme,
        ElementId::NamedInteger("library.details".into(), tile.index as u64),
        tile,
        "details",
        Icon::Info,
        format!("View details for {}", display_name(&tile.card)),
        open(screen, &tile.card.name, DetailTab::Overview),
        cx,
    )
}

pub(super) fn edit_button(
    theme: &Theme,
    screen: &Entity<LibraryScreen>,
    tile: &Tile,
    cx: &App,
) -> Stateful<Div> {
    icon_button(
        theme,
        ElementId::NamedInteger("library.edit".into(), tile.index as u64),
        tile,
        "edit",
        Icon::Pencil,
        format!("Edit {}", display_name(&tile.card)),
        open(screen, &tile.card.name, DetailTab::Profiles),
        cx,
    )
}

/// A handler that opens Hero Detail for `name` on `tab`.
pub(super) fn open(
    screen: &Entity<LibraryScreen>,
    name: &str,
    tab: DetailTab,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let screen = screen.clone();
    let name = name.to_owned();
    move |window, cx| {
        super::open_detail(&screen, &name, tab, window, cx);
    }
}

/// Double click on a card or row opens its details (Classic `useLibraryHitboxClicks`); a single
/// click only selects it (the list does that).
pub(super) fn on_double_click(el: Div, screen: &Entity<LibraryScreen>, name: &str) -> Div {
    let open = open(screen, name, DetailTab::Overview);
    el.on_mouse_down(MouseButton::Left, move |event, window, cx| {
        if event.click_count == 2 {
            open(window, cx);
        }
    })
}

/// The selected card's border (Classic `--selected`).
pub(super) fn selection_border(el: Div, theme: &Theme, selected: bool) -> Div {
    el.border(theme.scaled(2.0)).border_color(if selected {
        theme.color(ColorToken::Accent)
    } else {
        gpui::transparent_black()
    })
}

/// The version badge (M4-15): the status stored with the profile's latest version
/// snapshot, toned by kind. `None` without a snapshot or a metadata store.
pub(super) fn version_badge(theme: &Theme, tile: &Tile) -> Option<Div> {
    use crosshook_view_model::version::VersionBadge;
    use crosshook_widgets::theme::styles::Tone;

    let status = tile.card.version?;
    let tone = match status.badge() {
        VersionBadge::Match => Tone::Success,
        VersionBadge::Mismatch => Tone::Warning,
        VersionBadge::Unknown => Tone::Neutral,
    };
    let index = tile.index;
    Some(
        styles::tone(theme, tone)
            .apply(div())
            .flex_none()
            .px(theme.spacing(8.0))
            .py(theme.spacing(2.0))
            .rounded(theme.length(LengthToken::RadiusMd))
            .border(theme.scaled(1.0))
            .text_size(theme.scaled(11.0))
            .debug_selector(move || format!("library.version.{index}:{}", status.label()))
            .child(status.label()),
    )
}
