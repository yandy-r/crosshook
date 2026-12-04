//! Sidebar Collections (YAN-800): the list, New Collection, the create/edit
//! dialog (`dialog`) and the view modal a row opens (`view`), over the bridge's
//! [`CollectionsPort`]. Data loads at startup, after each mutation the shell
//! makes and after each Library collections change — no polling.

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::library::collections::CollectionRow;
use crosshook_widgets::focus::{A11y, Focusable, Role, Zone};
use crosshook_widgets::form::TextInputState;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::Theme;
use gpui::{App, AppContext as _, Context, Entity, Window};

mod dialog;
mod import;
mod import_render;
mod view;

use super::Shell;
use crate::bridge::call;
use dialog::Dialog;
use import::ImportModal;
use view::ViewModal;

/// Focus id of the New Collection sidebar button.
pub const NEW_ID: &str = "nav.collections.new";
/// Focus id of the Import Preset sidebar button.
pub const IMPORT_ID: &str = "nav.collections.import";
/// Focus id prefix of a collection row (`nav.collection.<id>`).
pub const ROW_PREFIX: &str = "nav.collection.";

/// The shell's collections state: rows plus the one open dialog, if any.
pub struct State {
    pub rows: Vec<CollectionRow>,
    pub loaded: bool,
    pub error: Option<String>,
    /// Bumped by each reload; only the newest reload's answer is applied.
    reload_generation: u64,
    name_input: Entity<TextInputState>,
    desc_input: Entity<TextInputState>,
    dialog: Rc<RefCell<Option<Dialog>>>,
    search_input: Entity<TextInputState>,
    view: Rc<RefCell<Option<ViewModal>>>,
    /// Bumped by each member read; only the newest read's answer is applied.
    members_generation: u64,
    /// Bumped by each defaults read, across view opens; only the newest is applied.
    defaults_generation: u64,
    /// Bumped by each effective-values read, across view opens; only the newest is applied.
    effective_generation: u64,
    /// Text input states of the view modal's env var rows, one pair per row.
    env_inputs: Rc<RefCell<Vec<(Entity<TextInputState>, Entity<TextInputState>)>>>,
    /// The import review, if one is open, and its two text fields.
    import: Rc<RefCell<Option<ImportModal>>>,
    import_name_input: Entity<TextInputState>,
    import_desc_input: Entity<TextInputState>,
    /// A preset is being chosen or previewed.
    importing: bool,
}

impl State {
    pub fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        Self {
            rows: Vec::new(),
            loaded: false,
            error: None,
            reload_generation: 0,
            name_input: cx.new(|cx| TextInputState::new(window, cx)),
            desc_input: cx.new(|cx| TextInputState::new(window, cx)),
            dialog: Rc::default(),
            search_input: cx.new(|cx| TextInputState::new(window, cx)),
            view: Rc::default(),
            members_generation: 0,
            defaults_generation: 0,
            effective_generation: 0,
            env_inputs: Rc::default(),
            import: Rc::default(),
            import_name_input: cx.new(|cx| TextInputState::new(window, cx)),
            import_desc_input: cx.new(|cx| TextInputState::new(window, cx)),
            importing: false,
        }
    }
}

impl Shell {
    /// Sidebar collection entries built this frame (rows + New button).
    pub fn collections_count(&self) -> usize {
        if self.collections_available() {
            self.collections.rows.len() + 1
        } else {
            0
        }
    }

    /// Empty/degraded note under the Collections heading, if any.
    pub fn collections_empty_text(&self) -> Option<&str> {
        if !self.collections_available() {
            Some("Collections unavailable")
        } else if let Some(error) = &self.collections.error {
            Some(error.as_str())
        } else if self.collections.loaded && self.collections.rows.is_empty() {
            Some("No collections yet. Create one or import a preset to group your profiles.")
        } else {
            None
        }
    }

    /// Sidebar collection rows (tests).
    pub fn collection_rows(&self) -> &[CollectionRow] {
        &self.collections.rows
    }

    /// The collections port, when the host gave one and the store is up.
    pub fn collections_available(&self) -> bool {
        self.host
            .collections
            .as_ref()
            .is_some_and(|port| port.available())
    }

    /// (Re)loads the sidebar list. Event-driven: startup and own mutations.
    pub fn reload_collections(&mut self, cx: &mut Context<Self>) {
        let Some(port) = self.host.collections.clone() else {
            self.collections.loaded = true;
            return;
        };
        if !port.available() {
            self.collections.loaded = true;
            return;
        }
        self.collections.reload_generation += 1;
        let generation = self.collections.reload_generation;
        let read = port.list();
        call(cx, read, move |shell: &mut Shell, result, cx| {
            // A newer reload started after this one: its answer wins, even if
            // this older read finishes later.
            if generation != shell.collections.reload_generation {
                return;
            }
            shell.collections.loaded = true;
            match result {
                Ok(rows) => {
                    shell.collections.rows = rows;
                    shell.collections.error = None;
                    shell.sync_collection_view(cx);
                    shell.sync_import_taken();
                }
                Err(error) => {
                    shell.collections.error = Some(one_line(&error.message, 200));
                }
            }
            cx.notify();
        })
        .detach();
    }

    /// Opens the create dialog.
    pub fn open_new_collection(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.open_collection_dialog(None, cx);
    }

    /// Opens the view modal for `id`; its Edit opens the edit dialog.
    pub fn open_collection(&mut self, id: &str, cx: &mut Context<Self>) {
        self.open_collection_view(id, cx);
    }
}

/// Sidebar rows for the collections, plus the New Collection button.
pub fn sidebar_items(
    shell: &Shell,
    theme: &Theme,
    variant: crate::shell::layout::SidebarVariant,
    cx: &App,
) -> Vec<Focusable> {
    let mut items: Vec<Focusable> = Vec::new();
    if !shell.collections_available() {
        return items;
    }
    for row in &shell.collections.rows {
        let me = shell.me.clone();
        let id = row.id.clone();
        let label = format!("{} ({} profiles)", row.name, row.profile_count);
        let face = super::chrome::collection_row(theme, variant, row);
        items.push(
            Focusable::new(
                format!("{ROW_PREFIX}{}", row.id),
                Zone::Sidebar,
                A11y::new(Role::Button, label),
                face,
            )
            .on_activate(move |_, cx| {
                me.update(cx, |shell, cx| shell.open_collection(&id, cx))
                    .ok();
            }),
        );
        let _ = cx;
    }
    let me = shell.me.clone();
    items.push(
        Focusable::new(
            NEW_ID,
            Zone::Sidebar,
            A11y::new(Role::Button, "New Collection"),
            super::chrome::collection_action_row(theme, variant, "+", "New Collection"),
        )
        .on_activate(move |window, cx| {
            me.update(cx, |shell, cx| shell.open_new_collection(window, cx))
                .ok();
        }),
    );
    let can_import = shell
        .host
        .collections
        .as_ref()
        .is_some_and(|port| port.dialogs().is_some());
    if can_import {
        let me = shell.me.clone();
        items.push(
            Focusable::new(
                IMPORT_ID,
                Zone::Sidebar,
                A11y::new(Role::Button, "Import Preset"),
                super::chrome::collection_action_row(theme, variant, "↓", "Import Preset"),
            )
            .on_activate(move |_, cx| {
                me.update(cx, Shell::import_collection_preset).ok();
            }),
        );
    }
    items
}
