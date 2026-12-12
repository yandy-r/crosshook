//! Section builders of the Trainer tab (see `super`): the trainer
//! summary, the hook list, and the injection configuration, drawn with
//! the profile editor's form primitives.

mod hooks;

use crosshook_view_model::hero::{
    InjectionFallback, InjectionMethod, InjectionStage, TrainerDraft,
};
use crosshook_view_model::profile::editor::{TrainerLoadingMode, TrainerTypeOption};
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::{
    Field, Select, SelectOption, SelectState, TextInput, TextInputState,
};
use crosshook_widgets::theme::styles::{ButtonVariant, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Entity, IntoElement as _, ParentElement as _, Styled as _, Window,
};

use super::super::header::chip;
use super::super::{button, muted, section};
use super::super::{HeroContext, HeroScreen};
use super::TrainerTab;
use crosshook_view_model::launch::LaunchMethod;
use crosshook_widgets::r#virtual::LogView;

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
    let face = div()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(crosshook_widgets::form::check_mark(theme, checked))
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

/// Builds the Trainer tab for the hero's active profile.
pub(crate) fn build(
    trainer: &Entity<TrainerTab>,
    screen: &Entity<HeroScreen>,
    _ctx: &HeroContext,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (active, method) = {
        let vm = &screen.read(cx).vm;
        (
            vm.active_profile().unwrap_or_default().to_owned(),
            vm.profile()
                .and_then(|load| load.ready())
                .and_then(|profile| profile.method)
                .unwrap_or(LaunchMethod::ProtonRun),
        )
    };
    trainer.update(cx, |tab, cx| {
        tab.ensure_states(window, cx);
        if !active.is_empty() {
            tab.sync_profile(&active, method, cx);
        }
    });
    let weak = trainer.downgrade();
    let snapshot = trainer.read(cx);
    let draft = snapshot.draft.clone();
    let editable = snapshot.port.is_some() && draft.is_some();
    let (tone, label, detail) = snapshot.chip();
    let conflict = snapshot.conflict;
    let loading = snapshot.loading;
    let load_error = snapshot.load_error.clone();
    let tail_len = snapshot.tail.len();
    let log = snapshot.log.clone();
    let clipboard = snapshot.clipboard.clone();
    let types = snapshot.trainer_types.clone();
    let open_hook = snapshot.open_hook.clone();
    let path_state = snapshot.path_input.clone();
    let hook_name_state = snapshot.hook_name_input.clone();
    let hook_path_state = snapshot.hook_path_input.clone();
    let dll_browse = hooks::DllBrowse {
        available: snapshot.can_browse_dll(),
        error: snapshot.dll_browse_error().map(str::to_owned),
    };
    let timeout_state = snapshot.timeout_input.clone();
    let has_discover = snapshot.discover.is_some();
    let discovered = snapshot.discovered.clone();
    let pending_switch = snapshot.pending_switch.is_some();
    let type_select = snapshot.type_select.clone();
    let loading_select = snapshot.loading_select.clone();
    let method_select = snapshot.method_select.clone();
    let stage_select = snapshot.stage_select.clone();
    let fallback_select = snapshot.fallback_select.clone();
    let version = snapshot.version.clone();

    let mut page = div().flex().flex_col().gap(theme.spacing(16.0));
    if has_discover {
        let weak_find = weak.clone();
        let find = button(
            theme,
            fid("discovery"),
            "Find a trainer…",
            None,
            ButtonVariant::Secondary,
            move |_, cx| {
                weak_find.update(cx, super::TrainerTab::open_discovery).ok();
            },
        );
        page = page.child(find.build(focus, window, cx));
        if let Some(selected) = &discovered {
            page = page.child(muted(
                theme,
                format!(
                    "Discovered trainer for {}: {}",
                    selected.game_name,
                    selected.trainer_name.as_deref().unwrap_or("trainer")
                ),
            ));
        }
    }
    if pending_switch {
        page = page.child(muted(
            theme,
            if matches!(tone, Tone::Danger) {
                "Trainer settings failed to save — fix the problem, then Retry to switch profiles."
            } else {
                "Saving trainer settings before switching profiles…"
            },
        ));
    }
    if !editable && draft.is_none() && !loading {
        page = page.child(muted(
            theme,
            "Trainer settings are read-only here. Edit in Profiles tab.",
        ));
    }
    if let Some(error) = &load_error {
        page = page.child(muted(
            theme,
            format!("Trainer settings could not be loaded: {error}"),
        ));
    }
    if loading && draft.is_none() {
        page = page.child(muted(theme, "Loading trainer settings…"));
    }
    if conflict {
        let keep = {
            let weak = weak.clone();
            button(
                theme,
                fid("conflict.keep"),
                "Keep my changes",
                None,
                ButtonVariant::Primary,
                move |_, cx| {
                    weak.update(cx, |tab, cx| tab.resolve_conflict(true, cx))
                        .ok();
                },
            )
        };
        let reload = {
            let weak = weak.clone();
            button(
                theme,
                fid("conflict.reload"),
                "Reload from disk",
                None,
                ButtonVariant::Secondary,
                move |_, cx| {
                    weak.update(cx, |tab, cx| tab.resolve_conflict(false, cx))
                        .ok();
                },
            )
        };
        page = page.child(
            section(theme, "Profile changed on disk")
                .child(muted(theme, "This profile changed outside CrossHook while you edited it. Keep your changes or reload the file."))
                .child(div().flex().gap(theme.spacing(8.0)).child(keep.build(focus, window, cx)).child(reload.build(focus, window, cx))),
        );
    }

    if let Some(draft) = &draft {
        page = page.child(trainer_section(
            draft,
            &types,
            editable,
            &path_state,
            &type_select,
            &loading_select,
            &weak,
            theme,
            focus,
            window,
            cx,
        ));
        page = page.child(hooks::hooks_section(
            draft,
            editable,
            tone,
            &label,
            detail.as_deref(),
            open_hook.as_deref(),
            &hook_name_state,
            &hook_path_state,
            &dll_browse,
            &weak,
            theme,
            focus,
            window,
            cx,
        ));
        page = page.child(injection_section(
            draft,
            editable,
            &method_select,
            &stage_select,
            &fallback_select,
            &timeout_state,
            &weak,
            theme,
            focus,
            window,
            cx,
        ));
    }

    if let Some(version) = super::version::version_section(&version, theme, focus, window, cx) {
        page = page.child(version);
    }

    // Injection log tail: selectable, copyable, capped at 200 rows.
    let mut tail_card = section(theme, "Recent injection log")
        .child(muted(
            theme,
            "Runtime-only trainer lifecycle events for the selected profile.",
        ))
        .child(chip(theme, Tone::Neutral, tail_len.to_string()));
    if tail_len == 0 {
        tail_card = tail_card.child(muted(
            theme,
            "No trainer or injection events recorded for this profile in this session.",
        ));
    } else {
        let weak_log = weak.clone();
        let mut view = LogView::new(fid("log"), "Recent injection log", &log);
        if let Some(clipboard) = clipboard {
            view = view.on_copy(move |text, _, cx| clipboard.write_text(&text, cx));
            let _ = weak_log;
        }
        tail_card = tail_card.child(
            div()
                .h(theme.scaled(220.0))
                .child(view.build(focus, window, cx)),
        );
    }
    page = page.child(tail_card);
    page.into_any_element()
}
