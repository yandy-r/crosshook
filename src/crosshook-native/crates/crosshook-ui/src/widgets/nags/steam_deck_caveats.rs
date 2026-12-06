//! The Steam Deck caveats nag: the known limitations on SteamOS 3.7+ Game
//! Mode, as Classic's review summary lists them.

use crosshook_view_model::nags::{DeckCaveats, NagId};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::icons::Icon;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::TextRole;
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{AnyElement, App, Entity, Window};

use super::{dismiss, docs, flat_line, frame, line, Banner, MAX_LINE};
use crate::screens::nag_board::NagBoard;

/// The nag's heading.
const TITLE: &str = "Steam Deck caveats";
/// The accessible name of its Open documentation button: the link is the
/// upstream issue tracker.
const DOCS_NAME: &str = "Open the Steam Deck caveats issue tracker";
/// The accessible name of its Dismiss button.
const DISMISS_LABEL: &str = "Dismiss Steam Deck caveats";

/// The Steam Deck caveats banner: the summary, one bullet per caveat and the
/// upstream issue tracker. Its controls, in Tab order: Open documentation
/// when the tracker link was kept, then Dismiss.
pub(super) fn banner(
    board: &Entity<NagBoard>,
    caveats: &DeckCaveats,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let id = NagId::SteamDeckCaveats;
    let mut actions = Vec::new();
    if let Some(url) = caveats.docs_url.as_deref() {
        actions.extend(docs(
            board,
            &id,
            url,
            DOCS_NAME.to_owned(),
            theme,
            focus,
            window,
            cx,
        ));
    }
    actions.push(dismiss(
        board,
        &id,
        DISMISS_LABEL.to_owned(),
        theme,
        focus,
        window,
        cx,
    ));
    let mut body = vec![line(theme, TextRole::Body, &caveats.description)];
    for item in &caveats.items {
        let item = one_line(item, MAX_LINE);
        if !item.is_empty() {
            body.push(flat_line(theme, TextRole::Body, format!("• {item}")));
        }
    }
    body.extend(
        caveats
            .docs_url
            .as_deref()
            .map(|url| line(theme, TextRole::Muted, url)),
    );
    frame(
        theme,
        Banner {
            id,
            title: TITLE.to_owned(),
            icon: (Icon::Info, ColorToken::AccentStrong),
            body,
            actions,
        },
        cx,
    )
}
