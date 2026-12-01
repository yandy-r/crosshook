//! Cache visible tile views by mode and position. A card is invalidated only when
//! its presentation changes, so selecting one does not render its neighbors.

use std::{cell::RefCell, collections::HashMap, ops::Range};

use crosshook_view_model::library::LibraryViewMode;
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, AppContext as _, Context, Entity, IntoElement, Render, Styled as _,
    WeakEntity, Window,
};

use super::{card::Tile, grid, list, LibraryScreen};
use crate::media::CoverState;

#[derive(Clone, Default)]
pub(super) struct Tiles(std::rc::Rc<RefCell<HashMap<(LibraryViewMode, usize), Entity<TileView>>>>);

impl Tiles {
    pub(super) fn retain(&self, mode: LibraryViewMode, range: Range<usize>) {
        self.0
            .borrow_mut()
            .retain(|&(m, i), _| m == mode && range.contains(&i));
    }

    pub(super) fn draw(
        &self,
        screen: &Entity<LibraryScreen>,
        theme: &Theme,
        mode: LibraryViewMode,
        tile: Tile,
        cx: &mut App,
    ) -> AnyElement {
        let key = (mode, tile.index);
        let existing = self.0.borrow().get(&key).cloned();
        let reused = existing.filter(|entity| {
            let old = entity.read(cx);
            old.theme == *theme && same_tile(&old.tile, &tile)
        });
        let entity = reused.unwrap_or_else(|| {
            // GPUI resolves a cached view's dirtiness before prepaint. Give a
            // changed tile a fresh identity so it renders in this frame.
            let entity = cx.new(|_| TileView {
                theme: theme.clone(),
                mode,
                tile,
                screen: screen.downgrade(),
            });
            self.0.borrow_mut().insert(key, entity.clone());
            entity
        });
        entity
            .cached(div().size_full().style().clone())
            .into_any_element()
    }
}

fn same_tile(a: &Tile, b: &Tile) -> bool {
    a.card == b.card
        && a.selected == b.selected
        && a.favorites_available == b.favorites_available
        && match (&a.cover, &b.cover) {
            (Some(CoverState::Ready(a)), Some(CoverState::Ready(b))) => {
                std::sync::Arc::ptr_eq(&a.image, &b.image)
            }
            (Some(CoverState::Loading), Some(CoverState::Loading))
            | (Some(CoverState::Missing), Some(CoverState::Missing))
            | (None, None) => true,
            _ => false,
        }
}

struct TileView {
    theme: Theme,
    mode: LibraryViewMode,
    tile: Tile,
    screen: WeakEntity<LibraryScreen>,
}

impl Render for TileView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(screen) = self.screen.upgrade() else {
            return div().into_any_element();
        };
        #[cfg(test)]
        super::tests::context::count_tile_render(&self.tile.card.name);
        match self.mode {
            LibraryViewMode::Grid => grid::card(&self.theme, &screen, &self.tile, cx),
            LibraryViewMode::List => list::row(&self.theme, &screen, &self.tile, cx),
        }
    }
}
