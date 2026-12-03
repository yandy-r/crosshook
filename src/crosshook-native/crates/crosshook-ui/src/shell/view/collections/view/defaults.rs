//! The view modal's launch-defaults editor (Classic
//! `CollectionLaunchDefaultsEditor`): method, network isolation and the
//! additive env vars, saved through the bridge (the store keeps the
//! collection's other overrides), and a member's effective values with a
//! collection / inherited tag on each.

use crosshook_view_model::library::collection_defaults::{
    effective_rows, DefaultsDraft, EffectiveLaunch, LaunchDefaults, LAUNCH_METHODS,
};
use crosshook_widgets::text::one_line;
use gpui::Context;

use super::super::super::Shell;
use crate::bridge::call;

/// Shown above the fields (Classic wording).
pub(super) const HINT: &str = "Collection defaults override the profile's launch settings, but local machine paths always win on top. Empty fields inherit the profile.";

/// The editor's state inside the open view modal.
#[derive(Clone, Default)]
pub(super) struct DefaultsEditor {
    pub(super) expanded: bool,
    /// `None` while the stored defaults load.
    pub(super) saved: Option<LaunchDefaults>,
    pub(super) load_error: Option<String>,
    pub(super) draft: DefaultsDraft,
    pub(super) saving: bool,
    pub(super) save_error: Option<String>,
    /// The member whose effective values are shown.
    pub(super) effective_for: Option<String>,
    pub(super) effective: Option<Result<EffectiveLaunch, String>>,
}

/// One draft edit from the editor's controls.
#[derive(Debug, Clone)]
pub(super) enum DraftEdit {
    Method(Option<String>),
    NetworkIsolation(Option<bool>),
    EnvKey(usize, String),
    EnvValue(usize, String),
    AddEnv,
    RemoveEnv(usize),
    ClearAll,
    Reset,
}

impl DefaultsEditor {
    /// Applies `edit` to the draft (pure state; the shell redraws).
    pub(super) fn apply(&mut self, edit: DraftEdit) {
        let draft = &mut self.draft;
        match edit {
            DraftEdit::Method(method) => draft.method = method,
            DraftEdit::NetworkIsolation(value) => draft.network_isolation = value,
            DraftEdit::EnvKey(index, key) => {
                if let Some(row) = draft.env.get_mut(index) {
                    row.key = key;
                }
            }
            DraftEdit::EnvValue(index, value) => {
                if let Some(row) = draft.env.get_mut(index) {
                    row.value = value;
                }
            }
            DraftEdit::AddEnv => draft.add_env_row(),
            DraftEdit::RemoveEnv(index) => {
                if index < draft.env.len() {
                    draft.env.remove(index);
                }
            }
            DraftEdit::ClearAll => *draft = DefaultsDraft::default(),
            DraftEdit::Reset => {
                *draft = self
                    .saved
                    .as_ref()
                    .map(DefaultsDraft::from_saved)
                    .unwrap_or_default();
                self.save_error = None;
            }
        }
    }

    /// The disclosure's accessible name (Classic marks active defaults).
    pub(super) fn heading(&self) -> &'static str {
        if self.saved.as_ref().is_some_and(LaunchDefaults::is_active) {
            "Collection launch defaults (active)"
        } else {
            "Collection launch defaults"
        }
    }
}

/// The method option buttons: `(suffix, label, value)`.
pub(super) fn method_options() -> impl Iterator<Item = (String, &'static str, Option<String>)> {
    LAUNCH_METHODS.iter().map(|(value, label)| {
        let suffix = if value.is_empty() { "inherit" } else { value };
        (
            format!("defaults.method.{suffix}"),
            *label,
            (!value.is_empty()).then(|| (*value).to_owned()),
        )
    })
}

/// The network isolation option buttons: `(suffix, label, value)`.
pub(super) const ISOLATION_OPTIONS: [(&str, &str, Option<bool>); 3] = [
    ("defaults.isolation.inherit", "(inherit)", None),
    ("defaults.isolation.on", "on", Some(true)),
    ("defaults.isolation.off", "off", Some(false)),
];

/// The effective rows as display lines: `label`, `value`, `source tag`.
pub(super) fn effective_lines(editor: &DefaultsEditor) -> Option<Result<Vec<String>, String>> {
    let saved = editor.saved.as_ref()?;
    match editor.effective.as_ref()? {
        Ok(effective) => Some(Ok(effective_rows(effective, saved)
            .into_iter()
            .map(|row| {
                format!(
                    "{}: {} ({})",
                    one_line(&row.label, 80),
                    one_line(&row.value, 200),
                    row.source.label()
                )
            })
            .collect())),
        Err(message) => Some(Err(message.clone())),
    }
}

/// Text for the overrides this editor keeps but does not show.
pub(super) fn other_overrides_note(editor: &DefaultsEditor) -> Option<String> {
    let saved = editor.saved.as_ref()?;
    (!saved.other_overrides.is_empty()).then(|| {
        format!(
            "Also set by this collection and kept on save: {}.",
            saved.other_overrides.join(", ")
        )
    })
}

impl Shell {
    /// The open view's defaults draft and effective lines (tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn collection_defaults_for_test(
        &self,
    ) -> Option<(DefaultsDraft, Option<Result<Vec<String>, String>>)> {
        let view = self.collections.view.borrow();
        let editor = &view.as_ref()?.defaults;
        Some((editor.draft.clone(), effective_lines(editor)))
    }

    /// Reads the open collection's stored defaults and re-anchors the draft.
    pub(super) fn reload_collection_defaults(&mut self, cx: &mut Context<Self>) {
        let (Some(port), Some(id)) = (self.host.collections.clone(), self.open_view_id()) else {
            return;
        };
        self.collections.defaults_generation += 1;
        let generation = self.collections.defaults_generation;
        let read = port.defaults(id.clone());
        call(cx, read, move |shell: &mut Shell, result, cx| {
            // A newer read (or a reopen) started after this one: its answer wins.
            if generation != shell.collections.defaults_generation {
                return;
            }
            if let Some(view) = shell.collections.view.borrow_mut().as_mut() {
                if view.row.id != id {
                    return;
                }
                let editor = &mut view.defaults;
                // A save's re-read ends the save: the editor stays locked until the draft
                // shows what was stored, so no edit made meanwhile is replaced.
                editor.saving = false;
                match result {
                    Ok(saved) => {
                        editor.draft = DefaultsDraft::from_saved(&saved);
                        editor.saved = Some(saved);
                        editor.load_error = None;
                    }
                    Err(error) => editor.load_error = Some(one_line(&error.message, 200)),
                }
            }
            shell.refresh_collection_effective(cx);
            cx.notify();
        })
        .detach();
    }

    /// Applies one draft edit from the editor's controls.
    pub(super) fn edit_collection_defaults(&mut self, edit: DraftEdit, cx: &mut Context<Self>) {
        if let Some(view) = self.collections.view.borrow_mut().as_mut() {
            if let DraftEdit::RemoveEnv(index) = edit {
                let mut inputs = self.collections.env_inputs.borrow_mut();
                if index < inputs.len() {
                    inputs.remove(index);
                }
            }
            view.defaults.apply(edit);
        }
        cx.notify();
    }

    /// Opens or closes the editor.
    pub(super) fn toggle_collection_defaults(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.collections.view.borrow_mut().as_mut() {
            view.defaults.expanded = !view.defaults.expanded;
        }
        cx.notify();
    }

    /// Saves the draft's fields, then re-reads the defaults and the effective values.
    pub(super) fn save_collection_defaults(&mut self, cx: &mut Context<Self>) {
        let Some(port) = self.host.collections.clone() else {
            return;
        };
        let request = {
            let mut view = self.collections.view.borrow_mut();
            let Some(view) = view.as_mut() else {
                return;
            };
            let editor = &mut view.defaults;
            if editor.saving || editor.saved.is_none() || editor.draft.blocked().is_some() {
                return;
            }
            editor.saving = true;
            editor.save_error = None;
            (view.row.id.clone(), editor.draft.edit())
        };
        cx.notify();
        let (id, edit) = request;
        let save = port.save_defaults(id.clone(), edit);
        call(cx, save, move |shell: &mut Shell, result, cx| {
            match &result {
                // Stay saving until the re-read lands (see `reload_collection_defaults`).
                Ok(()) => shell.reload_collection_defaults(cx),
                // A failed save keeps the draft and unlocks the editor.
                Err(error) => {
                    if let Some(view) = shell.collections.view.borrow_mut().as_mut() {
                        if view.row.id == id {
                            view.defaults.saving = false;
                            view.defaults.save_error = Some(one_line(&error.message, 200));
                        }
                    }
                }
            }
            cx.notify();
        })
        .detach();
    }

    /// Shows the effective values of the member `step` places after the current one.
    pub(super) fn step_collection_effective(&mut self, step: isize, cx: &mut Context<Self>) {
        if let Some(view) = self.collections.view.borrow_mut().as_mut() {
            let names = shown_names(view);
            if names.is_empty() {
                return;
            }
            let current = view
                .defaults
                .effective_for
                .as_ref()
                .and_then(|name| names.iter().position(|n| n == name))
                .unwrap_or(0);
            let len = names.len() as isize;
            let next = (current as isize + step).rem_euclid(len) as usize;
            view.defaults.effective_for = Some(names[next].clone());
            view.defaults.effective = None;
        }
        self.fetch_collection_effective(cx);
    }

    /// Keeps the effective member valid (the first member when unset or gone) and re-reads
    /// its effective values.
    pub(super) fn refresh_collection_effective(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.collections.view.borrow_mut().as_mut() {
            let names = shown_names(view);
            let keep = view
                .defaults
                .effective_for
                .as_ref()
                .is_some_and(|name| names.contains(name));
            if !keep {
                view.defaults.effective_for = names.first().cloned();
                view.defaults.effective = None;
            }
        }
        self.fetch_collection_effective(cx);
    }

    fn fetch_collection_effective(&mut self, cx: &mut Context<Self>) {
        let Some(port) = self.host.collections.clone() else {
            return;
        };
        let target = self.collections.view.borrow().as_ref().and_then(|view| {
            view.defaults
                .effective_for
                .clone()
                .map(|name| (view.row.id.clone(), name))
        });
        let Some((id, name)) = target else {
            return;
        };
        self.collections.effective_generation += 1;
        let generation = self.collections.effective_generation;
        let read = port.effective(id.clone(), name.clone());
        call(cx, read, move |shell: &mut Shell, result, cx| {
            // A newer read (after a save, a member change or a reopen) wins.
            if generation != shell.collections.effective_generation {
                return;
            }
            if let Some(view) = shell.collections.view.borrow_mut().as_mut() {
                let current = view.row.id == id
                    && view.defaults.effective_for.as_deref() == Some(name.as_str());
                if current {
                    view.defaults.effective =
                        Some(result.map_err(|error| one_line(&error.message, 200)));
                }
            }
            cx.notify();
        })
        .detach();
    }

    fn open_view_id(&self) -> Option<String> {
        self.collections
            .view
            .borrow()
            .as_ref()
            .map(|view| view.row.id.clone())
    }
}

/// The members the modal lists (joined with the Library), the only ones whose effective
/// values can be shown.
fn shown_names(view: &super::ViewModal) -> Vec<String> {
    view.members
        .as_ref()
        .map(|members| members.iter().map(|member| member.name.clone()).collect())
        .unwrap_or_default()
}

/// Keeps one pair of text input states per env row, creating the missing ones.
pub(super) fn sync_env_inputs(
    inputs: &mut Vec<(
        gpui::Entity<crosshook_widgets::form::TextInputState>,
        gpui::Entity<crosshook_widgets::form::TextInputState>,
    )>,
    rows: usize,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) {
    use gpui::AppContext as _;
    inputs.truncate(rows);
    while inputs.len() < rows {
        let key = cx.new(|cx| crosshook_widgets::form::TextInputState::new(window, cx));
        let value = cx.new(|cx| crosshook_widgets::form::TextInputState::new(window, cx));
        inputs.push((key, value));
    }
}
