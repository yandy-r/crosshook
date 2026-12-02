//! [`Suggestions`]: the rows a [`super::TextInput`] offers under the field while the user types,
//! through GPUI Kit's `Input::list` (the counterpart of an HTML `<input list>`).

use gpui::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, ParentElement as _,
    SharedString, Task, Window,
};
use gpui_component::input::InputState;
use gpui_component::list::{ListDelegate, ListItem, ListState};
use gpui_component::IndexPath;

use crate::focus::FocusId;

/// The suggestions a text input offers while the user types, as an HTML `<input list>` does: the
/// field still takes any text, the rows only help type it.
///
/// A screen creates one per field and keeps it (`Suggestions::new(window, cx)`), replaces the
/// options when they change ([`Suggestions::set`], for example when a lookup finishes) and
/// attaches it with [`super::TextInput::suggestions`]. A clone is the same suggestions, and one
/// belongs to one field: the row the user accepts is written into the field that drew it last.
///
/// The rows are the options containing the typed text, case-insensitively, in the order given,
/// except an option that is exactly the typed text (there is nothing to complete); an empty field
/// offers every option. Matching is local and synchronous: nothing here does I/O. Kit draws the
/// rows under the field while it has focus, with nothing highlighted until Down; Up and Down move
/// the highlight, Enter or a click replaces the field's text with the row's (one undoable edit,
/// reported through `on_change` like typing) and closes the rows, and Enter on the typed text
/// submits it as before. Escape closes the rows. A disabled field offers none (and Kit offers
/// none for a read-only input), and an empty `Suggestions` shows nothing.
///
/// Debug selectors: `text-input-suggestion:<id>:<index>` is the row of option `index` (its
/// position in the options given to [`Suggestions::set`]) while that row is drawn. The rows are
/// Kit list items, named by their text.
#[derive(Clone)]
pub struct Suggestions {
    list: Entity<ListState<SuggestionList>>,
}

impl Suggestions {
    /// A screen creates it once and keeps it.
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            list: cx.new(|cx| ListState::new(SuggestionList::default(), window, cx)),
        }
    }

    /// Replaces the options, in the order given. The rows for the text the user typed so far are
    /// filtered again, so options that arrive mid-typing show at once.
    pub fn set(&self, options: impl IntoIterator<Item = impl Into<SharedString>>, cx: &mut App) {
        let options: Vec<SharedString> = options.into_iter().map(Into::into).collect();
        self.list.update(cx, |list, cx| {
            if list.delegate().options.items() == options {
                return;
            }
            list.delegate_mut().set(options);
            cx.notify();
        });
    }

    /// How many options there are.
    pub fn len(&self, cx: &App) -> usize {
        self.list.read(cx).delegate().options.len()
    }

    /// Whether there is nothing to offer (the field then behaves as a plain text input).
    pub fn is_empty(&self, cx: &App) -> bool {
        self.list.read(cx).delegate().options.is_empty()
    }

    /// Binds the rows to the input `id` names (a row writes its text into `input`) and returns
    /// the list Kit shows under the field.
    pub(in crate::form) fn attached<'a>(
        &'a self,
        id: &FocusId,
        input: &Entity<InputState>,
        cx: &mut App,
    ) -> &'a Entity<ListState<SuggestionList>> {
        let bound = {
            let list = self.list.read(cx).delegate();
            list.input.as_ref() == Some(input) && list.id == id.as_str()
        };
        if !bound {
            self.list.update(cx, |list, _| {
                let list = list.delegate_mut();
                list.input = Some(input.clone());
                list.id = id.as_str().to_owned();
            });
        }
        &self.list
    }
}

/// What [`Suggestions`] keeps in its Kit list: the options, the rows the last search found and
/// the input a row writes into. Kit's `Input::list` is generic over it, so it is visible to the
/// rest of `form`.
#[derive(Default)]
pub(in crate::form) struct SuggestionList {
    /// The input a row writes its text into, bound when the suggestions are attached.
    input: Option<Entity<InputState>>,
    /// The field's focus id, the prefix of its rows' debug selectors.
    id: String,
    options: SuggestionOptions,
    /// The text the last search looked for.
    query: String,
    /// The rows found for `query`: indices into the options, in order.
    matches: Vec<usize>,
    /// The highlighted row, as Kit reports it before a confirm.
    selected: Option<IndexPath>,
}

impl SuggestionList {
    fn set(&mut self, options: Vec<SharedString>) {
        self.options = SuggestionOptions::new(options);
        let query = self.query.clone();
        self.search(&query);
    }

    fn search(&mut self, query: &str) {
        self.query.clear();
        self.query.push_str(query);
        self.matches = self.options.matching(query);
    }

    /// The option of row `ix`, if the row exists.
    fn option(&self, ix: Option<IndexPath>) -> Option<SharedString> {
        let index = *self.matches.get(ix?.row)?;
        self.options.get(index).cloned()
    }
}

impl ListDelegate for SuggestionList {
    type Item = ListItem;

    /// Finds the rows locally; a search is done at once.
    fn perform_search(
        &mut self,
        query: &str,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) -> Task<()> {
        self.search(query);
        Task::ready(())
    }

    fn items_count(&self, _: usize, _: &App) -> usize {
        self.matches.len()
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let option = self.option(Some(ix))?;
        let selector = format!("text-input-suggestion:{}:{}", self.id, self.matches[ix.row]);
        Some(
            ListItem::new(ix.row)
                .accessibility_label(option.clone())
                .debug_selector(move || selector.clone())
                .child(option),
        )
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) {
        self.selected = ix;
    }

    /// Puts the highlighted row's text in the field, which reports it like typing. Kit calls
    /// this after `set_selected_index`, and closes the rows itself.
    fn confirm(&mut self, _: bool, window: &mut Window, cx: &mut Context<ListState<Self>>) {
        let Some(input) = self.input.clone() else {
            return;
        };
        let Some(option) = self.option(self.selected) else {
            return;
        };
        input.update(cx, |input, cx| input.replace_all(option, window, cx));
    }
}

/// The options and their lowercase forms, so a search folds only the typed text.
#[derive(Default)]
struct SuggestionOptions {
    items: Vec<SharedString>,
    folded: Vec<String>,
}

impl SuggestionOptions {
    fn new(items: Vec<SharedString>) -> Self {
        let folded = items.iter().map(|item| item.to_lowercase()).collect();
        Self { items, folded }
    }

    /// The indices of the options containing `query`, case-insensitively, in order, except one
    /// that is exactly `query`. An empty `query` matches every option.
    fn matching(&self, query: &str) -> Vec<usize> {
        let needle = query.to_lowercase();
        self.items
            .iter()
            .zip(&self.folded)
            .enumerate()
            .filter(|(_, (item, folded))| item.as_str() != query && folded.contains(&needle))
            .map(|(index, _)| index)
            .collect()
    }

    fn len(&self) -> usize {
        self.items.len()
    }

    fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn get(&self, index: usize) -> Option<&SharedString> {
        self.items.get(index)
    }

    fn items(&self) -> &[SharedString] {
        &self.items
    }
}

#[cfg(test)]
mod tests {
    use super::SuggestionOptions;

    fn options(items: &[&str]) -> SuggestionOptions {
        SuggestionOptions::new(items.iter().copied().map(Into::into).collect())
    }

    #[test]
    fn rows_keep_the_options_order_and_skip_the_exact_match() {
        let options = options(&[
            "Elden Ring",
            "Elden Ring Nightreign",
            "The Elden",
            "elden",
            "Other",
        ]);
        // Case-insensitive substring matches, each in the order given.
        assert_eq!(options.matching("el"), [0, 1, 2, 3]);
        assert_eq!(options.matching("ELDEN RING"), [0, 1]);
        // The typed text itself is not offered; a longer or differently cased one is.
        assert_eq!(options.matching("Elden Ring"), [1]);
        assert_eq!(options.matching("elden"), [0, 1, 2]);
        // An empty field offers everything; a miss offers nothing.
        assert_eq!(options.matching(""), [0, 1, 2, 3, 4]);
        assert!(options.matching("hollow").is_empty());
    }

    #[test]
    fn duplicate_options_each_get_a_row() {
        let options = options(&["Elden", "Elden", "Other"]);
        assert_eq!(options.matching("el"), [0, 1]);
        assert!(options.matching("Elden").is_empty());
    }
}
