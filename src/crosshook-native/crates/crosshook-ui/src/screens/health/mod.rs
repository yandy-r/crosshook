//! The native Health dashboard (M4-04, YAN-783): Classic `HealthDashboardPage`.
//!
//! The page paints from the cached snapshots and the startup batch, then follows app
//! events: the startup batch's finish, profile changes and bus lag ([`crate::bridge::health_intent`]).
//! Nothing polls. Re-checks (all profiles, or one) are service calls whose results the
//! view-model applies; the issue table is a [`VirtualTable`] over the view-model's
//! sorted, filtered rows.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use crosshook_view_model::health::{
    CachedSnapshot, HealthDashboard, HealthIntent, Report, SortDirection as VmDirection, SortField,
};
use crosshook_widgets::form::TextInputState;
use crosshook_widgets::r#virtual::{SortDirection, SortState, VirtualTableState};
use crosshook_widgets::theme::Theme;
use gpui::{AppContext as _, Context, Entity, Task, Window};

use crate::bridge::{self, EffectRunner};

mod details;
mod table;
mod view;

pub use view::build;

/// Prefix of every focus id on the page.
pub const FOCUS_PREFIX: &str = "health.";
/// Focus id of "Re-check All": the route's default focus.
pub const RECHECK_ALL_ID: &str = "health.recheck-all";
/// Focus id of the issue table (its rows are `health.table.rows`).
pub const TABLE_ID: &str = "health.table";
/// Height of a table row.
pub const ROW_HEIGHT: f32 = 36.0;
/// Height of the table's scrolled viewport.
pub const TABLE_HEIGHT: f32 = 420.0;
/// How long the search waits after the last keystroke before it filters.
pub const SEARCH_DEBOUNCE: Duration = Duration::from_millis(150);

/// Subscribes the page to app events (production: [`crate::bridge::health_host`]).
pub type EventsFn = Rc<dyn Fn(&mut Context<HealthScreen>) -> Task<()>>;

/// What the page needs from outside the view.
#[derive(Clone)]
pub struct HealthHost {
    /// Runs the view-model's effects.
    pub runner: Rc<dyn EffectRunner<HealthDashboard>>,
    /// Starts the page's one app-event subscription.
    pub events: EventsFn,
}

/// The page's state.
pub struct HealthScreen {
    vm: HealthDashboard,
    runner: Rc<dyn EffectRunner<HealthDashboard>>,
    live: VirtualTableState<Arc<Report>>,
    cached: VirtualTableState<CachedSnapshot>,
    /// The visible rows last handed to the table.
    shown: Option<Arc<Vec<usize>>>,
    shown_cached: Option<Arc<Vec<CachedSnapshot>>>,
    search: Entity<TextInputState>,
    /// The search box text (the view-model gets it after [`SEARCH_DEBOUNCE`]).
    search_text: String,
    debounce: Option<Task<()>>,
    /// The profile whose details show under the table.
    selected: Option<String>,
    _events: Task<()>,
}

impl HealthScreen {
    /// Builds the page, subscribes to app events and loads the first paint.
    pub fn new(host: HealthHost, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = Theme::global(cx).clone();
        let row = theme.scaled(ROW_HEIGHT);
        let events = (host.events)(cx);
        let mut screen = Self {
            vm: HealthDashboard::default(),
            runner: host.runner,
            live: VirtualTableState::new(table::live_columns(), Vec::new(), row),
            cached: VirtualTableState::new(table::cached_columns(), Vec::new(), row),
            shown: None,
            shown_cached: None,
            search: cx.new(|cx| TextInputState::new(window, cx)),
            search_text: String::new(),
            debounce: None,
            selected: None,
            _events: events,
        };
        screen.send(HealthIntent::Mount, cx);
        screen
    }

    /// The view-model (tests and the bench probe).
    pub fn model(&self) -> &HealthDashboard {
        &self.vm
    }

    /// The live table's state (tests and the bench probe).
    pub fn live_table(&self) -> &VirtualTableState<Arc<Report>> {
        &self.live
    }

    /// The profile whose details are shown.
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Reduces `intent` and runs its effects.
    pub fn send(&mut self, intent: HealthIntent, cx: &mut Context<Self>) {
        let runner = self.runner.clone();
        bridge::dispatch_observed(
            self,
            intent,
            |screen| &mut screen.vm,
            Self::sync_tables,
            &runner,
            cx,
        );
    }

    /// Hands the view-model's rows to the tables when they changed.
    fn sync_tables(&mut self, _: &mut Context<Self>) {
        let visible = self.vm.visible().clone();
        if self
            .shown
            .as_ref()
            .is_none_or(|shown| !Arc::ptr_eq(shown, &visible))
        {
            let rows = self.vm.rows();
            self.live.set_rows(
                visible
                    .iter()
                    .filter_map(|&index| rows.get(index).cloned())
                    .collect(),
            );
            self.live.show_sort(Some(table_sort(self.vm.sort())));
            self.shown = Some(visible);
        }
        let cached = self.vm.cached().clone();
        if self
            .shown_cached
            .as_ref()
            .is_none_or(|shown| !Arc::ptr_eq(shown, &cached))
        {
            self.cached.set_rows(self.vm.cached_rows());
            self.shown_cached = Some(cached);
        }
        // The details follow their row: gone or filtered out, they close.
        if let Some(name) = &self.selected {
            let rows = self.vm.rows();
            let shown = self
                .vm
                .visible()
                .iter()
                .any(|&index| rows.get(index).is_some_and(|r| &r.name == name));
            if !shown {
                self.selected = None;
            }
        }
    }

    /// The search box changed: filter after a short pause.
    fn search_changed(&mut self, text: String, cx: &mut Context<Self>) {
        self.search_text = text;
        let delay = cx.background_executor().timer(SEARCH_DEBOUNCE);
        self.debounce = Some(cx.spawn(async move |screen, cx| {
            delay.await;
            _ = screen.update(cx, |screen, cx| {
                screen.debounce = None;
                let query = screen.search_text.clone();
                screen.send(HealthIntent::Search(query), cx);
            });
        }));
    }

    /// Shows the details of the displayed row `row` under the table, or hides them on a
    /// second activation of the same row.
    fn activate_row(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(name) = self
            .vm
            .visible()
            .get(row)
            .and_then(|&index| self.vm.rows().get(index))
            .map(|report| report.name.clone())
        else {
            return;
        };
        self.selected = if self.selected.as_deref() == Some(name.as_str()) {
            None
        } else {
            Some(name)
        };
        cx.notify();
    }
}

/// The widget's sort arrow for the view-model's sort.
fn table_sort(sort: crosshook_view_model::health::Sort) -> SortState {
    SortState {
        column: table::column_of(sort.field),
        direction: match sort.direction {
            VmDirection::Ascending => SortDirection::Ascending,
            VmDirection::Descending => SortDirection::Descending,
        },
    }
}

/// The sort field of a live-table column, if it sorts.
fn field_of(column: usize) -> Option<SortField> {
    SortField::ALL
        .into_iter()
        .find(|field| table::column_of(*field) == column)
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
