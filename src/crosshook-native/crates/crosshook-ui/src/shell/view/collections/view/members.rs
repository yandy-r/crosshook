//! The view modal's members: read and joined with the Library, each one's
//! row, and where its Open / Launch / Edit go.

use crosshook_view_model::library::collection_view::CollectionMember;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{div, AnyElement, Context, IntoElement as _, ParentElement as _, Styled as _};

use super::super::super::Shell;
use crate::bridge::call;
use crate::screens::library::DetailTab;

impl Shell {
    /// Reads the open collection's members, joined with the Library's game names. Like Classic,
    /// a member the Library does not list is not shown once the Library has its profiles.
    pub(super) fn reload_collection_members(&mut self, cx: &mut Context<Self>) {
        let Some(port) = self.host.collections.clone() else {
            return;
        };
        let Some(id) = self
            .collections
            .view
            .borrow()
            .as_ref()
            .map(|view| view.row.id.clone())
        else {
            return;
        };
        let read = port.members(id.clone());
        call(cx, read, move |shell: &mut Shell, result, cx| {
            let members = match result {
                Ok(names) => Ok(shell.collection_members(names, cx)),
                Err(error) => Err(one_line(&error.message, 200)),
            };
            if let Some(view) = shell.collections.view.borrow_mut().as_mut() {
                if view.row.id != id {
                    return;
                }
                match members {
                    Ok(members) => view.members = Some(members),
                    Err(message) => {
                        view.members = Some(Vec::new());
                        view.error = Some(message);
                    }
                }
            }
            cx.notify();
        })
        .detach();
    }

    fn collection_members(&self, names: Vec<String>, cx: &gpui::App) -> Vec<CollectionMember> {
        let library_loaded = self.library.as_ref().is_some_and(|library| {
            library.read(cx).view_model().load_state()
                == crosshook_view_model::library::LoadState::Loaded
        });
        names
            .into_iter()
            .filter_map(|name| match self.hero_card(&name, cx) {
                Some(card) => Some(CollectionMember {
                    name,
                    game: Some(card.game_name),
                }),
                None if library_loaded => None,
                None => Some(CollectionMember { name, game: None }),
            })
            .collect()
    }

    /// A member's Open / Launch / Edit: close the modal, then go where the Library card's
    /// own Open details / Launch / Edit go (the Library's detail callback), once this
    /// update has ended.
    pub(super) fn open_member(
        &mut self,
        name: &str,
        tab: DetailTab,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.close_collection_view(cx);
        let Some(library) = self.library.clone() else {
            return;
        };
        let name = name.to_owned();
        window.defer(cx, move |window, cx| {
            crate::screens::library::open_detail(&library, &name, tab, window, cx);
        });
    }
}

/// One member: its name and game, then Open, Launch and Edit.
pub(super) fn member_row(
    theme: &Theme,
    member: &CollectionMember,
    mut button: impl FnMut(&str, &str, DetailTab) -> AnyElement,
) -> AnyElement {
    let name = one_line(&member.name, 120);
    let label = match member.game.as_deref() {
        Some(game) if game != member.name => format!("{name} · {}", one_line(game, 120)),
        _ => name,
    };
    let open = button("open", "Open", DetailTab::Overview);
    let launch = button("launch", "Launch", DetailTab::LaunchOptions);
    let edit = button("edit", "Edit", DetailTab::Profiles);
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div().flex_1().overflow_hidden())
                .child(label),
        )
        .child(open)
        .child(launch)
        .child(edit)
        .into_any_element()
}
