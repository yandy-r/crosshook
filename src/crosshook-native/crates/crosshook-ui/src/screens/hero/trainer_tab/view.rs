//! Section builders of the Trainer tab (see `super`): the trainer
//! summary, the hook list, and the injection configuration, drawn with
//! the profile editor's form primitives.

use crosshook_view_model::hero::{
    InjectionFallback, InjectionMethod, InjectionStage, LoadedDllHook, TrainerDraft,
};
use crosshook_view_model::profile::editor::{TrainerLoadingMode, TrainerTypeOption};
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::{
    Field, Select, SelectOption, SelectState, TextInput, TextInputState,
};
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, Entity, IntoElement as _, ParentElement as _, Styled as _, Window,
};

use super::super::header::chip;
use super::super::{button, muted, section};
use super::TrainerTab;

pub(super) fn fid(suffix: &str) -> FocusId {
    FocusId::from(format!("{}.{suffix}", super::PREFIX))
}

pub(super) fn trainer_section(
    draft: &TrainerDraft,
    types: &[TrainerTypeOption],
    editable: bool,
    path_state: &Option<Entity<TextInputState>>,
    type_select: &Entity<SelectState>,
    loading_select: &Entity<SelectState>,
    weak: &gpui::WeakEntity<TrainerTab>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut type_options: Vec<SelectOption<String>> = types
        .iter()
        .map(|entry| SelectOption::new(entry.id.clone(), entry.display_name.clone()))
        .collect();
    if !type_options
        .iter()
        .any(|option| option.value == draft.trainer_type)
    {
        type_options.push(SelectOption::new(
            draft.trainer_type.clone(),
            draft.trainer_type.clone(),
        ));
    }
    if type_options.is_empty() {
        type_options.push(SelectOption::new("unknown".to_owned(), "Unknown"));
    }
    let path_field = match path_state {
        Some(state) => {
            let weak = weak.clone();
            Field::new(fid("path").as_str().to_owned(), "Trainer Path")
                .help("Trainer executable for this profile.")
                .child(
                    TextInput::new(
                        fid("path").as_str().to_owned(),
                        state,
                        draft.trainer_path.clone(),
                    )
                    .label("Trainer Path")
                    .placeholder("/path/to/trainer.exe")
                    .disabled(!editable)
                    .on_change(move |value, _, cx| {
                        weak.update(cx, |tab, cx| {
                            if let Some(draft) = &mut tab.draft {
                                draft.trainer_path = value;
                            }
                            tab.edited(cx);
                        })
                        .ok();
                    })
                    .build(focus, window, cx),
                )
                .into_any_element()
        }
        None => muted(theme, draft.trainer_path.clone()).into_any_element(),
    };
    let type_field = {
        let weak = weak.clone();
        let selected = draft.trainer_type.clone();
        Field::new(
            fid("type").as_str().to_owned(),
            "Trainer type (offline scoring)",
        )
        .help("Used for offline readiness scoring.")
        .child(
            Select::new(fid("type"), type_select, type_options, Some(&selected))
                .label("Trainer type (offline scoring)")
                .disabled(!editable)
                .on_change(move |value: &String, _, cx| {
                    let value = value.clone();
                    weak.update(cx, |tab, cx| {
                        if let Some(draft) = &mut tab.draft {
                            draft.trainer_type = value;
                        }
                        tab.edited(cx);
                    })
                    .ok();
                })
                .build(focus, window, cx),
        )
        .into_any_element()
    };
    let loading_field = {
        let weak = weak.clone();
        let options = TrainerLoadingMode::ALL
            .iter()
            .map(|mode| SelectOption::new(*mode, mode.label()))
            .collect::<Vec<_>>();
        Field::new(fid("loading-mode").as_str().to_owned(), "Trainer Loading Mode")
            .help("Use the original trainer location by default so stateful bundles like Aurora keep one shared install.")
            .child(
                Select::new(fid("loading-mode"), loading_select, options, Some(&draft.loading_mode))
                    .label("Trainer Loading Mode")
                    .disabled(!editable)
                    .on_change(move |value: &TrainerLoadingMode, _, cx| {
                        let value = *value;
                        weak.update(cx, |tab, cx| {
                            if let Some(draft) = &mut tab.draft {
                                draft.loading_mode = value;
                            }
                            tab.edited(cx);
                        })
                        .ok();
                    })
                    .build(focus, window, cx),
            )
            .into_any_element()
    };
    let gamescope = toggle(
        theme,
        fid("gamescope"),
        "Trainer gamescope",
        draft.gamescope_enabled,
        editable,
        {
            let weak = weak.clone();
            move |_, cx| {
                weak.update(cx, |tab, cx| {
                    if let Some(draft) = &mut tab.draft {
                        draft.gamescope_enabled = !draft.gamescope_enabled;
                        draft.gamescope_from_game = false;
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
    let mut card = section(theme, "Trainer")
        .child(path_field)
        .child(type_field)
        .child(loading_field)
        .child(gamescope);
    if draft.gamescope_from_game && draft.gamescope_enabled {
        card = card.child(muted(
            theme,
            "Trainer gamescope is auto-generated from the game config. Edit any value here and save the profile to create a trainer-specific override.",
        ));
    }
    card.into_any_element()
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
            if hook.has_dll_hint() {
                row = row.child(muted(theme, "DLL hook paths usually end in .dll."));
            }
            row = row.child(div().flex().child(remove.build(focus, window, cx)));
        }
    }
    row.into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn injection_section(
    draft: &TrainerDraft,
    editable: bool,
    method_select: &Entity<SelectState>,
    stage_select: &Entity<SelectState>,
    fallback_select: &Entity<SelectState>,
    timeout_state: &Option<Entity<TextInputState>>,
    weak: &gpui::WeakEntity<TrainerTab>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let method_field = {
        let weak = weak.clone();
        let options = InjectionMethod::ALL
            .iter()
            .map(|m| SelectOption::new(*m, m.label()))
            .collect::<Vec<_>>();
        Field::new(fid("injection.method").as_str().to_owned(), "Method")
            .help("Stored preference for a future trainer injection runtime.")
            .child(
                Select::new(
                    fid("injection.method"),
                    method_select,
                    options,
                    Some(&draft.injection.method),
                )
                .label("Method")
                .disabled(!editable)
                .on_change(move |value: &InjectionMethod, _, cx| {
                    let value = *value;
                    weak.update(cx, |tab, cx| {
                        if let Some(draft) = &mut tab.draft {
                            draft.injection.method = value;
                        }
                        tab.edited(cx);
                    })
                    .ok();
                })
                .build(focus, window, cx),
            )
            .into_any_element()
    };
    let stage_field = {
        let weak = weak.clone();
        let options = InjectionStage::ALL
            .iter()
            .map(|s| SelectOption::new(*s, s.label()))
            .collect::<Vec<_>>();
        Field::new(fid("injection.stage").as_str().to_owned(), "Stage")
            .help("Defines when a stored DLL hook would be considered eligible.")
            .child(
                Select::new(
                    fid("injection.stage"),
                    stage_select,
                    options,
                    Some(&draft.injection.stage),
                )
                .label("Stage")
                .disabled(!editable)
                .on_change(move |value: &InjectionStage, _, cx| {
                    let value = *value;
                    weak.update(cx, |tab, cx| {
                        if let Some(draft) = &mut tab.draft {
                            draft.injection.stage = value;
                        }
                        tab.edited(cx);
                    })
                    .ok();
                })
                .build(focus, window, cx),
            )
            .into_any_element()
    };
    let timeout_field = match timeout_state {
        Some(state) => {
            let weak = weak.clone();
            Field::new(fid("injection.timeout").as_str().to_owned(), "Timeout (ms)")
                .help("Stored wait budget for future injection support. Use 0 for no wait.")
                .child(
                    TextInput::new(
                        fid("injection.timeout").as_str().to_owned(),
                        state,
                        draft.injection.timeout_ms.to_string(),
                    )
                    .label("Timeout (ms)")
                    .disabled(!editable)
                    .on_change(move |value, _, cx| {
                        weak.update(cx, |tab, cx| {
                            if let Some(draft) = &mut tab.draft {
                                draft.injection.timeout_ms =
                                    crosshook_view_model::hero::clamp_timeout(&value);
                            }
                            tab.edited(cx);
                        })
                        .ok();
                    })
                    .build(focus, window, cx),
                )
                .into_any_element()
        }
        None => muted(theme, draft.injection.timeout_ms.to_string()).into_any_element(),
    };
    let fallback_field = {
        let weak = weak.clone();
        let options = InjectionFallback::ALL
            .iter()
            .map(|f| SelectOption::new(*f, f.label()))
            .collect::<Vec<_>>();
        Field::new(fid("injection.fallback").as_str().to_owned(), "Fallback")
            .help("Stored behavior for future runtime failures.")
            .child(
                Select::new(
                    fid("injection.fallback"),
                    fallback_select,
                    options,
                    Some(&draft.injection.fallback),
                )
                .label("Fallback")
                .disabled(!editable)
                .on_change(move |value: &InjectionFallback, _, cx| {
                    let value = *value;
                    weak.update(cx, |tab, cx| {
                        if let Some(draft) = &mut tab.draft {
                            draft.injection.fallback = value;
                        }
                        tab.edited(cx);
                    })
                    .ok();
                })
                .build(focus, window, cx),
            )
            .into_any_element()
    };
    section(theme, "Injection configuration")
        .child(muted(theme, "DLL injection settings are stored on the profile. No DLL injection engine runs from this editor yet."))
        .child(chip(theme, Tone::Neutral, "Stored only"))
        .child(method_field)
        .child(stage_field)
        .child(timeout_field)
        .child(fallback_field)
        .into_any_element()
}

pub(super) fn toggle(
    theme: &Theme,
    id: FocusId,
    label: &str,
    checked: bool,
    enabled: bool,
    on_activate: impl Fn(&mut Window, &mut App) + 'static,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mark = if checked { "☑" } else { "☐" };
    let face = div()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(
            div()
                .text_color(theme.color(ColorToken::Accent))
                .child(mark),
        )
        .child(label.to_owned());
    Focusable::new(
        id,
        Zone::Content,
        A11y::new(Role::Checkbox, label.to_owned()).checked(checked),
        face,
    )
    .disabled(!enabled)
    .on_activate(on_activate)
    .build(focus, window, cx)
}
