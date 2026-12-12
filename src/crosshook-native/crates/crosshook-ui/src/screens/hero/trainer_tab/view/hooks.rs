//! The loaded-DLL hook list of the Trainer tab (see `super`).

use crosshook_view_model::hero::{LoadedDllHook, TrainerDraft};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Field, TextInput, TextInputState};
use crosshook_widgets::theme::styles::{self, TextRole, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Entity, IntoElement as _, ParentElement as _, Styled as _, Window,
};

use super::super::super::header::chip;
use super::super::super::{button, muted, section};
use super::super::TrainerTab;
use super::{fid, toggle};
use crosshook_widgets::theme::styles::ButtonVariant;

/// What the open hook's path field offers besides typing.
pub(super) struct DllBrowse {
    /// Whether a chooser is wired (shows Browse).
    pub available: bool,
    /// Why the last Browse failed, if it did.
    pub error: Option<String>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn hooks_section(
    draft: &TrainerDraft,
    editable: bool,
    tone: Tone,
    label: &str,
    detail: Option<&str>,
    open_hook: Option<&str>,
    hook_name_state: &Option<Entity<TextInputState>>,
    hook_path_state: &Option<Entity<TextInputState>>,
    dll_browse: &DllBrowse,
    weak: &gpui::WeakEntity<TrainerTab>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut card = section(theme, "Loaded DLL hooks").child(
        div()
            .flex()
            .items_center()
            .gap(theme.spacing(8.0))
            .child(chip(theme, tone, label.to_owned()))
            .child(chip(
                theme,
                Tone::Neutral,
                draft.injection.loaded_hooks.len().to_string(),
            )),
    );
    if let Some(detail) = detail {
        card = card.child(muted(theme, detail.to_owned()));
    }
    if matches!(tone, Tone::Danger) {
        // A failed save keeps its draft; Retry writes it without forcing
        // another edit (the machine's bounded retries may be exhausted).
        let weak = weak.clone();
        let retry = button(
            theme,
            fid("retry"),
            "Retry",
            None,
            ButtonVariant::Secondary,
            move |_, cx| {
                weak.update(cx, super::super::TrainerTab::retry).ok();
            },
        );
        card = card.child(div().flex().child(retry.build(focus, window, cx)));
    }
    if draft.injection.loaded_hooks.is_empty() {
        card = card.child(muted(theme, "No loaded DLL hooks declared."));
    }
    for (index, hook) in draft.injection.loaded_hooks.iter().enumerate() {
        card = card.child(hook_row(
            hook,
            index,
            editable,
            open_hook == Some(hook.id.as_str()),
            hook_name_state,
            hook_path_state,
            dll_browse,
            weak,
            theme,
            focus,
            window,
            cx,
        ));
    }
    let attach = {
        let weak = weak.clone();
        button(
            theme,
            fid("hooks.attach"),
            "+ Attach DLL",
            None,
            ButtonVariant::Secondary,
            move |_, cx| {
                weak.update(cx, |tab, cx| {
                    tab.hook_counter += 1;
                    let id = format!("loaded-dll-hook-{}", tab.hook_counter);
                    // Skip ids already in use after a reload.
                    if let Some(draft) = &mut tab.draft {
                        let mut id = id;
                        while draft
                            .injection
                            .loaded_hooks
                            .iter()
                            .any(|hook| hook.id == id)
                        {
                            tab.hook_counter += 1;
                            id = format!("loaded-dll-hook-{}", tab.hook_counter);
                        }
                        draft.injection.loaded_hooks.push(LoadedDllHook {
                            id,
                            name: "Loaded DLL hook".into(),
                            path: String::new(),
                            enabled: true,
                        });
                    }
                    tab.edited(cx);
                })
                .ok();
            },
        )
    };
    if editable {
        card = card.child(div().flex().child(attach.build(focus, window, cx)));
    }
    card.into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn hook_row(
    hook: &LoadedDllHook,
    index: usize,
    editable: bool,
    open: bool,
    hook_name_state: &Option<Entity<TextInputState>>,
    hook_path_state: &Option<Entity<TextInputState>>,
    dll_browse: &DllBrowse,
    weak: &gpui::WeakEntity<TrainerTab>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    if hook.is_invalid() {
        let weak2 = weak.clone();
        let id = hook.id.clone();
        let remove = button(
            theme,
            fid(&format!("hook.{index}.remove")),
            "Remove",
            None,
            ButtonVariant::Secondary,
            move |_, cx| {
                let id = id.clone();
                weak2
                    .update(cx, |tab, cx| {
                        if let Some(draft) = &mut tab.draft {
                            draft.injection.loaded_hooks.retain(|h| h.id != id);
                        }
                        if tab.open_hook.as_deref() == Some(id.as_str()) {
                            tab.open_hook = None;
                        }
                        tab.edited(cx);
                    })
                    .ok();
            },
        );
        return div()
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .child(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .child("Invalid DLL hook"),
            )
            .child(muted(
                theme,
                "Remove this row and attach the DLL hook again.",
            ))
            .child(div().flex().child(remove.build(focus, window, cx)))
            .into_any_element();
    }
    let toggle_control = toggle(
        theme,
        fid(&format!("hook.{index}.toggle")),
        if hook.enabled { "Enabled" } else { "Disabled" },
        hook.enabled,
        editable,
        {
            let weak = weak.clone();
            let id = hook.id.clone();
            move |_, cx| {
                let id = id.clone();
                weak.update(cx, |tab, cx| {
                    if let Some(draft) = &mut tab.draft {
                        if let Some(hook) =
                            draft.injection.loaded_hooks.iter_mut().find(|h| h.id == id)
                        {
                            hook.enabled = !hook.enabled;
                        }
                    }
                    tab.edited(cx);
                })
                .ok();
            }
        },
        focus,
        window,
        cx,
    );
    let mut row = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(4.0))
        .child(toggle_control)
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .child(hook.name.clone()),
        )
        .child(muted(
            theme,
            if hook.path.trim().is_empty() {
                "No DLL path set".to_owned()
            } else {
                hook.path.clone()
            },
        ));
    if hook.has_dll_hint() {
        row = row.child(muted(theme, "Expected a DLL path ending in .dll."));
    }
    let edit = {
        let weak = weak.clone();
        let id = hook.id.clone();
        button(
            theme,
            fid(&format!("hook.{index}.edit")),
            format!("Edit {}", hook.name),
            None,
            ButtonVariant::Secondary,
            move |_, cx| {
                let id = id.clone();
                weak.update(cx, |tab, cx| {
                    tab.open_hook = if tab.open_hook.as_deref() == Some(id.as_str()) {
                        None
                    } else {
                        Some(id)
                    };
                    cx.notify();
                })
                .ok();
            },
        )
    };
    row = row.child(div().flex().child(edit.build(focus, window, cx)));
    if open {
        if let (Some(name_state), Some(path_state)) = (hook_name_state, hook_path_state) {
            let name_field = {
                let weak = weak.clone();
                let id = hook.id.clone();
                Field::new(
                    fid(&format!("hook.{index}.name")).as_str().to_owned(),
                    "Name",
                )
                .child(
                    TextInput::new(
                        fid(&format!("hook.{index}.name")).as_str().to_owned(),
                        name_state,
                        hook.name.clone(),
                    )
                    .label("Name")
                    .disabled(!editable)
                    .on_change(move |value, _, cx| {
                        let id = id.clone();
                        weak.update(cx, |tab, cx| {
                            if let Some(draft) = &mut tab.draft {
                                if let Some(hook) =
                                    draft.injection.loaded_hooks.iter_mut().find(|h| h.id == id)
                                {
                                    hook.name = value;
                                }
                            }
                            tab.edited(cx);
                        })
                        .ok();
                    })
                    .build(focus, window, cx),
                )
                .into_any_element()
            };
            let path_field = {
                let weak = weak.clone();
                let id = hook.id.clone();
                Field::new(
                    fid(&format!("hook.{index}.path")).as_str().to_owned(),
                    "DLL path",
                )
                .child(
                    TextInput::new(
                        fid(&format!("hook.{index}.path")).as_str().to_owned(),
                        path_state,
                        hook.path.clone(),
                    )
                    .label("DLL path")
                    .placeholder("/path/to/hook.dll")
                    .disabled(!editable)
                    .on_change(move |value, _, cx| {
                        let id = id.clone();
                        weak.update(cx, |tab, cx| {
                            if let Some(draft) = &mut tab.draft {
                                if let Some(hook) =
                                    draft.injection.loaded_hooks.iter_mut().find(|h| h.id == id)
                                {
                                    hook.path = value;
                                }
                            }
                            tab.edited(cx);
                        })
                        .ok();
                    })
                    .build(focus, window, cx),
                )
                .into_any_element()
            };
            let remove = {
                let weak = weak.clone();
                let id = hook.id.clone();
                button(
                    theme,
                    fid(&format!("hook.{index}.remove-open")),
                    "Remove",
                    None,
                    ButtonVariant::Secondary,
                    move |_, cx| {
                        let id = id.clone();
                        weak.update(cx, |tab, cx| {
                            if let Some(draft) = &mut tab.draft {
                                draft.injection.loaded_hooks.retain(|h| h.id != id);
                            }
                            tab.open_hook = None;
                            tab.edited(cx);
                        })
                        .ok();
                    },
                )
            };
            row = row.child(name_field).child(path_field);
            if editable && dll_browse.available {
                let weak = weak.clone();
                let id = hook.id.clone();
                let browse = button(
                    theme,
                    fid(&format!("hook.{index}.browse")),
                    "Browse",
                    None,
                    ButtonVariant::Secondary,
                    move |_, cx| {
                        let id = id.clone();
                        weak.update(cx, |tab, cx| tab.browse_hook_dll(id, cx)).ok();
                    },
                );
                row = row.child(div().flex().child(browse.build(focus, window, cx)));
            }
            if let Some(error) = &dll_browse.error {
                row = row.child(muted(theme, error.clone()));
            }
            if hook.has_dll_hint() {
                row = row.child(muted(theme, "DLL hook paths usually end in .dll."));
            }
            row = row.child(div().flex().child(remove.build(focus, window, cx)));
        }
    }
    row.into_any_element()
}
