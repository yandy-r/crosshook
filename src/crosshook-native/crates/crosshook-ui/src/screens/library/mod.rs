//! The Library page (M2-01): toolbar, a virtualized grid or list of profile cards, and the
//! loading, empty and error states.
//!
//! Parity oracle: Classic `LibraryPage.tsx`, `LibraryToolbar.tsx`, `LibraryGrid.tsx`,
//! `LibraryList.tsx`, `LibraryCard.tsx` and `LibraryListRow.tsx`.
//!
//! State lives in [`LibraryViewModel`] (search, filter, sort, view mode, selection, favorites,
//! running sessions); this module only draws it and turns input into intents. Service calls run
//! through the [`LibraryHost`]'s effect runner (the bridge's `LibraryEffects` in production), and
//! app events arrive through its event subscription, so nothing here polls or blocks.
//!
//! - Search filters in memory on every keystroke, as Classic does (`useLibraryProfiles` has no
//!   debounce); there is no service call per keystroke.
//! - Cover art is requested for the visible window plus one row of prefetch at a time, through
//!   one [`CoverArt`] cache, never one request per card.
//! - Currently Playing comes from session events plus one snapshot at mount.
//! - Hero Detail (`crate::screens::hero`) opens through [`LibraryHost::open_detail`], which
//!   the shell fills. Every Launch entry (the card button, the context menu and the
//!   inspector) opens its launch-options tab, as Classic's `handleLaunch` does: a game starts
//!   only from Hero Detail's Launch Game button.
//! - Add game (toolbar and empty library) opens the onboarding wizard in create mode through
//!   [`LibraryHost::add_game`], which the shell fills; a profile it creates becomes the selection
//!   ([`LibraryScreen::select_created`], Classic `handleAddGameComplete`).
//! - Import from Steam (toolbar and empty library) opens the Steam import dialog
//!   (`steam_import`) when the host gives a [`LibraryHost::steam_import`] port; without one the
//!   buttons stay disabled with a tooltip.
//! - The startup report's auto-load profile is selected once the list has loaded
//!   ([`auto_load`], Classic `ProfileContext.tsx`).

mod actions;
mod auto_load;
mod card;
mod collections;
pub(crate) use card::display_name;
pub(crate) mod context_rail;
mod grid;
pub(crate) mod inspector;
mod list;
mod menu;
mod new_collection;
mod rails;
mod states;
mod steam_import;
mod steam_import_rows;
mod tiles;
mod toolbar;

use std::rc::Rc;

use crate::screens::profiles::workspace::ProfileWorkspaceView;
use crosshook_view_model::library::selection::Selection;

use crosshook_view_model::library::{
    LibraryFilter, LibraryIntent, LibraryNotice, LibraryViewMode, LibraryViewModel,
};
use crosshook_view_model::navigation::history::Viewport;
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::overlay::{Overlays, ToastSpec};
use crosshook_widgets::r#virtual::{GridSpec, Layout, VirtualListState};
use crosshook_widgets::theme::{LengthToken, Theme};
use gpui::{
    div, AnyElement, App, AppContext as _, Context, Entity, IntoElement as _, ParentElement as _,
    Styled as _, Subscription, Task, Window,
};
use gpui_component::input::{InputEvent, InputState};

pub use actions::{bind_keys, ToggleFavoriteAtCursor, LIBRARY_CONTEXT};
pub use auto_load::AutoLoadFn;
pub use toolbar::SEARCH_ID;

use crate::bridge::{self, CollectionsPort, EffectRunner, SteamImportPort, UiEvent};
use crate::media::{CoverArt, CoverSource};

/// Subscribes the screen to app events (the bridge maps them to library intents). The task is
/// kept for the screen's lifetime.
pub type EventsFn = Rc<dyn Fn(&mut Context<LibraryScreen>) -> Task<()>>;
/// Opens Hero Detail for a profile on a tab.
pub type OpenDetailFn = Rc<dyn Fn(&str, DetailTab, &mut Window, &mut App)>;
/// Opens the onboarding wizard in create mode (Add game).
pub type AddGameFn = Rc<dyn Fn(&mut Window, &mut App)>;
/// Creates the profile workspace on first use, with the shell’s overlays.
pub type CrudFactory = Rc<dyn Fn(Overlays, &mut Window, &mut App) -> Entity<ProfileWorkspaceView>>;

/// The Hero Detail tab a card action asks for (Classic `HeroDetailTabId`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailTab {
    /// Enter, double click, the details button.
    Overview,
    /// The card, menu and inspector Launch buttons: Hero Detail's Launch Game button is
    /// where a game starts.
    LaunchOptions,
    /// The Edit button.
    Profiles,
}

/// Height of a list row, in logical pixels (Classic `.crosshook-library-list-row`).
pub const LIST_ROW_HEIGHT: f32 = 72.0;
/// Card aspect (height / width), Classic `--crosshook-library-card-aspect: 3 / 4`.
pub const CARD_ASPECT: f32 = 4.0 / 3.0;

/// What the Library needs from outside the view.
#[derive(Clone)]
pub struct LibraryHost {
    /// Runs the view-model's effects (profiles, favorites, view mode, running sessions).
    pub runner: Rc<dyn EffectRunner<LibraryViewModel>>,
    /// Starts the app-event subscription.
    pub events: EventsFn,
    /// Loads cover art.
    pub covers: Rc<dyn CoverSource>,
    /// Whether favorites can be stored (the metadata store is available).
    pub favorites_available: bool,
    /// Opens Hero Detail. A host without it can show a toast.
    pub open_detail: Option<OpenDetailFn>,
    /// Opens the onboarding wizard to add a game. Filled by the shell; without it the Add
    /// game controls stay disabled.
    pub add_game: Option<AddGameFn>,
    pub crud: Option<CrudFactory>,
    pub selection: Option<Rc<dyn EffectRunner<Selection>>>,
    /// Collection membership for the card menu's Add to collection. `None` disables it.
    pub collections: Option<Rc<dyn CollectionsPort>>,
    /// Reads the startup report's auto-load profile once, at mount. `None` selects nothing.
    pub auto_load: Option<AutoLoadFn>,
    /// The Steam library scan and import. `None` keeps Import from Steam disabled.
    pub steam_import: Option<Rc<dyn SteamImportPort>>,
}

/// The Library page's state: the view-model, the search field, the two virtual lists and the
/// cover cache.
pub struct LibraryScreen {
    vm: LibraryViewModel,
    runner: Rc<dyn EffectRunner<LibraryViewModel>>,
    open_detail: Option<OpenDetailFn>,
    add_game: Option<AddGameFn>,
    crud: Option<CrudFactory>,
    workspace: Option<Entity<ProfileWorkspaceView>>,
    collections: Option<Rc<dyn CollectionsPort>>,
    /// Bumped after a collection mutation this screen made; the shell
    /// watches it to refresh the sidebar (YAN-800).
    collections_revision: u64,
    new_collection: new_collection::DialogSlot,
    steam_import: steam_import::Slot,
    rails: rails::Rails,
    tiles: tiles::Tiles,
    overlays: Overlays,
    covers: Entity<CoverArt>,
    search: Entity<InputState>,
    grid: VirtualListState,
    /// The geometry `grid` was built with.
    grid_spec: GridSpec,
    rows: VirtualListState,
    /// Notices already shown as toasts.
    notices_seen: u64,
    /// The startup auto-load selection, until it is applied or skipped.
    auto_load: auto_load::AutoLoad,
    _events: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl LibraryScreen {
    /// Builds the screen and mounts it: subscribes to app events first, then loads the
    /// profiles, the running-sessions snapshot and the stored view mode, so no session change
    /// falls between the snapshot and the subscription.
    pub fn new(
        host: LibraryHost,
        overlays: Overlays,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = Theme::global(cx).clone();
        let covers = cx.new(|cx| CoverArt::new(host.covers.clone(), cx));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search games..."));
        let subscriptions = vec![
            cx.observe(&covers, |_, _, cx| cx.notify()),
            cx.subscribe_in(&search, window, Self::on_search),
            cx.observe_self(Self::flush_notices),
        ];
        let events = (host.events)(cx);
        let mut screen = Self {
            vm: LibraryViewModel::default(),
            runner: host.runner,
            open_detail: host.open_detail,
            add_game: host.add_game,
            crud: host.crud,
            workspace: None,
            collections: host.collections,
            collections_revision: 0,
            new_collection: new_collection::DialogSlot::new(window, cx),
            steam_import: steam_import::Slot::new(host.steam_import),
            rails: rails::Rails::new(host.selection),
            tiles: tiles::Tiles::default(),
            overlays,
            covers,
            search,
            grid: VirtualListState::new(Layout::Grid(grid_spec(&theme)), 0),
            grid_spec: grid_spec(&theme),
            rows: VirtualListState::new(
                Layout::Rows {
                    height: theme.scaled(LIST_ROW_HEIGHT),
                },
                0,
            ),
            notices_seen: 0,
            auto_load: auto_load::AutoLoad::Done,
            _events: events,
            _subscriptions: subscriptions,
        };
        for intent in [
            LibraryIntent::SetFavoritesAvailable(host.favorites_available),
            LibraryIntent::Refresh,
            LibraryIntent::Start,
            LibraryIntent::LoadViewMode,
        ] {
            screen.send(intent, cx);
        }
        screen.start_auto_load(host.auto_load.as_ref(), cx);
        screen
    }

    /// Applies one app event. Art changes and a lagged bus invalidate decoded
    /// textures before the normal event-driven view-model update.
    pub(crate) fn on_app_event(&mut self, event: UiEvent, cx: &mut Context<Self>) {
        self.rail_event(&event, cx);
        if matches!(event, UiEvent::Resync | UiEvent::GameArtChanged) {
            self.covers.update(cx, CoverArt::invalidate_all);
        }
        for intent in bridge::library_intents(event) {
            self.send(intent, cx);
        }
    }

    /// Reduces `intent` and runs its effects (see [`bridge::dispatch`]).
    pub fn send(&mut self, intent: LibraryIntent, cx: &mut Context<Self>) {
        // A reload (resync, profile change, Retry) also asks again for art that was missing,
        // e.g. after the network came back. `want` runs on the next frame.
        if intent == LibraryIntent::Refresh {
            self.covers.update(cx, |covers, _| covers.retry_missing());
        }
        let runner = self.runner.clone();
        bridge::dispatch_observed(
            self,
            intent,
            |screen| &mut screen.vm,
            Self::after_reduce,
            &runner,
            cx,
        );
    }

    /// Runs after every view-model change: the pending startup auto-load, then the inspector.
    fn after_reduce(&mut self, cx: &mut Context<Self>) {
        self.apply_auto_load(cx);
        self.sync_inspector(cx);
    }

    /// Selects the profile the wizard just created (Classic `handleAddGameComplete`) and reloads
    /// the list, so the card is there to be selected (the selection is a name; it shows once the
    /// card exists, as after a rename). The search and filter are cleared first, so a search,
    /// Favorites or Currently Running cannot hide the new card. The grid or list scrolls to it on
    /// its own: the render puts its cursor on the selected card, and moving the cursor scrolls it
    /// into view.
    pub(crate) fn select_created(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_every_card(window, cx);
        self.send(LibraryIntent::Select(Some(name)), cx);
        self.send(LibraryIntent::Refresh, cx);
    }

    /// Clears the search box and resets the filter to All. Setting the box's text emits no
    /// change event, so the query is sent too.
    fn show_every_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.vm.query().is_empty() {
            self.search
                .update(cx, |search, cx| search.set_value("", window, cx));
            self.send(LibraryIntent::SetQuery(String::new()), cx);
        }
        if self.vm.filter() != LibraryFilter::All {
            self.send(LibraryIntent::SetFilter(LibraryFilter::All), cx);
        }
    }

    /// The view-model, for tests and later panes (inspector, Hero Detail).
    /// Collection mutations this screen has completed (shell sidebar sync).
    pub fn collections_revision(&self) -> u64 {
        self.collections_revision
    }

    /// Records a completed collection mutation for the shell to observe.
    pub(crate) fn note_collection_mutation(&mut self) {
        self.collections_revision += 1;
    }

    pub fn view_model(&self) -> &LibraryViewModel {
        &self.vm
    }

    /// Focus id of the grid or list (whichever the view mode draws); its cursor follows the
    /// selection, so focusing it returns to the selected card (leaving Hero Detail).
    pub fn items_focus_id(&self) -> FocusId {
        FocusId::from(match self.vm.view_mode() {
            LibraryViewMode::Grid => grid::GRID_ID,
            LibraryViewMode::List => list::LIST_ID,
        })
    }

    /// The visible Library mode's scroll and profile selection.
    pub(crate) fn navigation_viewport(&self) -> Viewport {
        Viewport {
            scroll_y: self
                .list_state()
                .fixed_scroll_offset()
                .map_or(0.0, f32::from),
            selection: self.vm.selected().map(|card| card.name.clone()),
        }
    }

    /// Restores a Library visit, retaining selection only when that profile still exists.
    pub(crate) fn restore_navigation_viewport(
        &mut self,
        viewport: &Viewport,
        cx: &mut Context<Self>,
    ) {
        let selection = viewport
            .selection
            .as_ref()
            .filter(|name| !self.vm.same_game_profiles(name).is_empty());
        self.send(LibraryIntent::Select(selection.cloned()), cx);
        let list = self.list_state();
        list.set_count(self.vm.visible_len());
        list.restore_fixed_viewport(gpui::px(viewport.scroll_y), self.vm.selected_index());
    }

    /// The list drawn for the current view mode.
    fn list_state(&self) -> &VirtualListState {
        match self.vm.view_mode() {
            LibraryViewMode::Grid => &self.grid,
            LibraryViewMode::List => &self.rows,
        }
    }

    fn on_search(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let InputEvent::Change = event {
            let query = input.read(cx).value().to_string();
            self.send(LibraryIntent::SetQuery(query), cx);
        }
    }

    /// Shows every notice not shown yet as a toast. Runs after each state change.
    fn flush_notices(&mut self, cx: &mut Context<Self>) {
        let fresh: Vec<(u64, ToastSpec)> = self
            .vm
            .notices_after(self.notices_seen)
            .map(|(seq, notice)| (seq, toast_for(notice)))
            .collect();
        for (seq, spec) in fresh {
            self.notices_seen = seq;
            self.overlays.toast(spec, cx);
        }
    }

    /// The grid state for the current theme: rebuilt (keeping the cursor) when a breakpoint or
    /// the UI scale changed the card size or gap, and the list row height kept in step.
    fn sync_geometry(&mut self, theme: &Theme) {
        let spec = grid_spec(theme);
        if self.grid_spec != spec {
            let state = VirtualListState::new(Layout::Grid(spec), self.grid.count());
            state.set_cursor(self.grid.cursor());
            self.grid = state;
            self.grid_spec = spec;
        }
        self.rows.set_row_height(theme.scaled(LIST_ROW_HEIGHT));
    }
}

/// Opens Hero Detail for `name`, or says it is not ported yet. Runs the host callback outside
/// any lease on the screen, so the callback may read or update it.
pub(crate) fn open_detail(
    screen: &Entity<LibraryScreen>,
    name: &str,
    tab: DetailTab,
    window: &mut Window,
    cx: &mut App,
) {
    let (open, overlays) = {
        let s = screen.read(cx);
        (s.open_detail.clone(), s.overlays.clone())
    };
    match open {
        Some(open) => open(name, tab, window, cx),
        None => {
            let mut spec = ToastSpec::info("Game details are not in the native preview yet");
            spec.body = Some("Open the Classic UI to launch or edit this game.".into());
            overlays.toast(spec, cx);
        }
    }
}

/// The grid geometry at the current UI scale.
fn grid_spec(theme: &Theme) -> GridSpec {
    let width = theme.length(LengthToken::LibraryCardWidth);
    GridSpec {
        min_cell_width: width,
        row_height: width * CARD_ASPECT,
        gap: theme.length(LengthToken::LibraryGridGap),
    }
}

fn toast_for(notice: &LibraryNotice) -> ToastSpec {
    match notice {
        LibraryNotice::FavoriteNotSaved { name, error } => {
            let mut spec = ToastSpec::warning("Favorite not saved");
            spec.body = Some(format!("{name}: {error}"));
            spec
        }
        LibraryNotice::ViewModeNotSaved(error) => {
            let mut spec = ToastSpec::warning("View mode not saved");
            spec.body = Some(format!("It applies until CrossHook closes. {error}"));
            spec
        }
    }
}

/// Builds the page content (toolbar and body) and registers its controls with `focus`, in Tab
/// order. The shell places it under the route banner.
pub fn build(
    screen: &Entity<LibraryScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    steam_import::apply_refocus(screen, focus, window, cx);
    let toolbar = toolbar::build(screen, &theme, focus, window, cx);
    let body = states::body(screen, &theme, focus, window, cx);
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(theme.spacing(16.0))
        .child(toolbar)
        .child(div().flex_1().min_h_0().child(body))
        .into_any_element()
}

#[cfg(test)]
mod tests;

pub(crate) fn rename(
    screen: &Entity<LibraryScreen>,
    name: &str,
    window: &mut Window,
    cx: &mut App,
) {
    menu::crud(
        screen,
        name,
        crate::screens::profiles::workspace::ProfileAction::Rename,
        window,
        cx,
    );
}
