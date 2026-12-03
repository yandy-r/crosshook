//! The view modal's members: read and joined with the Library, each one's
//! row, and where its Open / Launch / Edit go.

#[cfg(any(test, feature = "test-support"))]
use crosshook_view_model::library::collection_view::filter_members;
use crosshook_view_model::library::collection_view::CollectionMember;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{div, AnyElement, Context, IntoElement as _, ParentElement as _, Styled as _};

use super::super::super::Shell;
use crate::bridge::call;
use crate::screens::library::DetailTab;

impl Shell {
    /// The open view modal's shown member names, after the search (tests);
    /// `None` when no view is open or its members are still loading.
    #[cfg(any(test, feature = "test-support"))]
    pub fn collection_view_members(&self) -> Option<Vec<String>> {
        let view = self.collections.view.borrow();
        let view = view.as_ref()?;
        let members = view.members.as_ref()?;
        Some(
            filter_members(members, &view.query)
                .into_iter()
                .map(|member| member.name)
                .collect(),
        )
    }

    /// The open view modal's member-read error (tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn collection_view_members_error(&self) -> Option<String> {
        self.collections
            .view
            .borrow()
            .as_ref()
            .and_then(|view| view.members_error.clone())
    }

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
        self.collections.members_generation += 1;
        let generation = self.collections.members_generation;
        let read = port.members(id.clone());
        call(cx, read, move |shell: &mut Shell, result, cx| {
            // A newer read started after this one: its answer wins.
            if generation != shell.collections.members_generation {
                return;
            }
            {
                let mut view = shell.collections.view.borrow_mut();
                let Some(view) = view.as_mut().filter(|view| view.row.id == id) else {
                    return;
                };
                match result {
                    Ok(names) => {
                        view.member_names = Some(names);
                        view.members_error = None;
                    }
                    Err(error) => {
                        view.member_names = Some(view.member_names.take().unwrap_or_default());
                        view.members_error = Some(one_line(&error.message, 200));
                    }
                }
            }
            shell.rejoin_collection_members(cx);
            // The error may have changed with the same members: redraw either way.
            cx.notify();
        })
        .detach();
    }

    /// Joins the open view's member names with the Library again: after a read, and whenever
    /// the Library changes (its first load included), so game names and the hidden-orphan
    /// rule follow the Library.
    pub(in crate::shell::view) fn rejoin_collection_members(&mut self, cx: &mut Context<Self>) {
        let names = self
            .collections
            .view
            .borrow()
            .as_ref()
            .and_then(|view| view.member_names.clone());
        let Some(names) = names else {
            return;
        };
        let members = self.collection_members(names, cx);
        if let Some(view) = self.collections.view.borrow_mut().as_mut() {
            if view.members.as_ref() == Some(&members) {
                return;
            }
            view.members = Some(members);
        }
        self.refresh_collection_effective(cx);
        cx.notify();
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
        if self.collection_view_busy() {
            return;
        }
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
