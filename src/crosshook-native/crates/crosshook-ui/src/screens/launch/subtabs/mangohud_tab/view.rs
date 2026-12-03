//! The MangoHud sub-tab's body (see `super`): the enable checkbox, the
//! capability banner with its actions, the activation hint and method note,
//! then the preset select, the display fields and the displayed stats.
//!
//! Parity oracle: React `MangoHudConfigPanel.tsx`. Classic folds the stats
//! into a `CollapsibleSection`; the native body draws them expanded (no
//! collapsible primitive yet; recorded in the parity checklist).

use std::rc::Rc;

use crosshook_view_model::launch::options::mangohud::{self as mh, method_note};
use crosshook_view_model::launch::options::{
    CapabilityGate, MangoHudPosition, MangoHudPreset, MangoHudRecord, MangoHudStat,
};
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::form::{Checkbox, Field, FieldStatus, Select, SelectOption, TextInput};
use crosshook_widgets::theme::styles::{ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, Styled as _, WeakEntity, Window,
};

use super::MangoHudTab;
use crate::screens::launch::subtabs::section::{
    alert_line, banner, button, conflict_choice, status_line, text_line, Section,
};

/// Focus id prefix of the tab's controls.
pub const PREFIX: &str = "launch.options.mangohud";

/// Everything one frame needs from the tab.
struct Frame {
    record: Option<MangoHudRecord>,
    presets: Rc<[MangoHudPreset]>,
    gate: CapabilityGate,
    overlay_enabled: Option<bool>,
    method: crosshook_view_model::launch::LaunchMethod,
    conflict: bool,
    load_error: Option<String>,
    switching: Option<String>,
    editable: bool,
    can_open_docs: bool,
    fps: (String, Option<&'static str>),
}

fn frame(tab: &MangoHudTab) -> Frame {
    Frame {
        record: tab.draft().cloned(),
        presets: tab.presets(),
        gate: tab.gate(),
        overlay_enabled: tab.overlay_enabled(),
        method: tab.method(),
        conflict: tab.conflict(),
        load_error: tab.load_error().map(str::to_owned),
        switching: tab.switching_notice(),
        editable: tab.body_editable(),
        can_open_docs: tab.can_open_docs(),
        fps: tab.fps_field(),
    }
}

/// The MangoHud section, with `chip` in the header's actions slot.
pub(crate) fn build(
    tab: &Entity<MangoHudTab>,
    chip: Option<AnyElement>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let frame = frame(tab.read(cx));
    let weak = tab.downgrade();
    let mut section =
        Section::new("launch.options.mangohud.section", mh::EYEBROW, mh::TITLE).actions(chip);
    if frame.conflict {
        let resolve = weak.clone();
        section = section.body(conflict_choice(
            theme,
            PREFIX,
            "This profile changed outside CrossHook while you edited its MangoHud config. Keep your changes or reload the file.",
            move |keep_mine, cx| {
                resolve
                    .update(cx, |tab, cx| tab.resolve_conflict(keep_mine, cx))
                    .ok();
            },
            focus,
            window,
            cx,
        ));
    }
    if let Some(error) = &frame.load_error {
        section = section.body(alert_line(
            theme,
            "launch.options.mangohud.error",
            &crosshook_widgets::text::one_line(error, 240),
        ));
    }
    if let Some(switching) = &frame.switching {
        return section
            .body(status_line(
                theme,
                "launch.options.mangohud.switching",
                &crosshook_widgets::text::one_line(switching, 240),
            ))
            .build(theme);
    }
    let Some(record) = frame.record.clone() else {
        if frame.load_error.is_none() {
            section = section.body(status_line(
                theme,
                "launch.options.mangohud.loading",
                "Loading MangoHud config…",
            ));
        }
        return section.build(theme);
    };
    let enable = weak.clone();
    section = section.body(
        Checkbox::new(format!("{PREFIX}.enabled"), mh::ENABLE_LABEL)
            .checked(record.enabled)
            .on_change(move |next, _, cx| {
                enable.update(cx, |tab, cx| tab.set_enabled(next, cx)).ok();
            })
            .build(focus, window, cx),
    );
    if let Some(gate) = capability(theme, &frame, &weak, focus, window, cx) {
        section = section.body(gate);
    }
    if let Some(hint) = frame
        .overlay_enabled
        .and_then(|on| record.activation_hint(on))
    {
        section = section.body(banner(
            theme,
            "launch.options.mangohud.hint",
            hint,
            Tone::Warning,
        ));
    }
    if let Some(note) = method_note(frame.method) {
        section = section.body(banner(
            theme,
            "launch.options.mangohud.method",
            note,
            Tone::Warning,
        ));
    }
    section
        .body(body(tab, &record, &frame, theme, focus, window, cx))
        .build(theme)
}

/// The capability banner and its actions; `None` without a rationale.
fn capability(
    theme: &Theme,
    frame: &Frame,
    weak: &WeakEntity<MangoHudTab>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let rationale = frame.gate.rationale.as_deref()?;
    let tone = if frame.gate.unavailable {
        Tone::Warning
    } else {
        Tone::Info
    };
    let mut actions = Vec::new();
    if frame.gate.install_command.is_some() {
        let copy = weak.clone();
        actions.push(button(
            theme,
            FocusId::new(format!("{PREFIX}.copy_install")),
            mh::COPY_INSTALL,
            ButtonVariant::Ghost,
            true,
            move |_, cx| {
                copy.update(cx, MangoHudTab::copy_install_command).ok();
            },
            focus,
            window,
            cx,
        ));
    }
    if frame.gate.docs_url.is_some() && frame.can_open_docs {
        let open = weak.clone();
        actions.push(button(
            theme,
            FocusId::new(format!("{PREFIX}.open_docs")),
            mh::OPEN_DOCS,
            ButtonVariant::Ghost,
            true,
            move |_, cx| {
                open.update(cx, MangoHudTab::open_docs).ok();
            },
            focus,
            window,
            cx,
        ));
    }
    Some(
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(8.0))
            .debug_selector(|| format!("{PREFIX}.capability"))
            .child(banner(
                theme,
                "launch.options.mangohud.capability",
                rationale,
                tone,
            ))
            .when(!actions.is_empty(), |block| {
                block.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(theme.spacing(8.0))
                        .children(actions),
                )
            })
            .into_any_element(),
    )
}

/// The body: dimmed and inert while the config is off or MangoHud is missing.
fn body(
    tab: &Entity<MangoHudTab>,
    record: &MangoHudRecord,
    frame: &Frame,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let disabled = !frame.editable;
    let mut body = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(20.0))
        .debug_selector(move || {
            format!(
                "{PREFIX}.body.{}",
                if disabled { "disabled" } else { "enabled" }
            )
        })
        .when(disabled, |body| body.opacity(0.4));
    if !frame.presets.is_empty() {
        body = body.child(presets(tab, record, frame, theme, focus, window, cx));
    }
    body.child(display(tab, record, frame, theme, focus, window, cx))
        .child(stats(tab, record, frame, theme, focus, window, cx))
        .into_any_element()
}

fn presets(
    tab: &Entity<MangoHudTab>,
    record: &MangoHudRecord,
    frame: &Frame,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let active = record.active_preset(&frame.presets);
    let value = active.map_or_else(String::new, |preset| preset.id.clone());
    let options = std::iter::once(SelectOption::new(String::new(), mh::CUSTOM))
        .chain(
            frame
                .presets
                .iter()
                .map(|preset| SelectOption::new(preset.id.clone(), preset.label.clone())),
        )
        .collect();
    let state = tab.update(cx, |tab, cx| tab.select_state(false, cx));
    let choose = tab.downgrade();
    let id = format!("{PREFIX}.preset");
    let select = Select::new(id.clone(), &state, options, Some(&value))
        .label(mh::PRESET_LABEL)
        .placeholder(mh::CUSTOM)
        .disabled(!frame.editable)
        .on_change(move |value: &String, _, cx| {
            choose
                .update(cx, |tab, cx| tab.choose_preset(value, cx))
                .ok();
        })
        .build(focus, window, cx);
    let mut field = Field::new(id, mh::PRESET_LABEL).child(select);
    if let Some(preset) = active {
        field = field.help(preset.description.clone());
    }
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(10.0))
        .child(text_line(theme, TextRole::Eyebrow, mh::PRESET_SECTION))
        .child(field)
        .into_any_element()
}

fn display(
    tab: &Entity<MangoHudTab>,
    record: &MangoHudRecord,
    frame: &Frame,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let options = std::iter::once(SelectOption::new(None, mh::POSITION_DEFAULT))
        .chain(
            MangoHudPosition::ALL
                .into_iter()
                .map(|position| SelectOption::new(Some(position), position.label())),
        )
        .collect();
    let state = tab.update(cx, |tab, cx| tab.select_state(true, cx));
    let choose = tab.downgrade();
    let position_id = format!("{PREFIX}.position");
    let position = Select::new(position_id.clone(), &state, options, Some(&record.position))
        .label(mh::POSITION_LABEL)
        .placeholder(mh::POSITION_DEFAULT)
        .disabled(!frame.editable)
        .on_change(move |value: &Option<MangoHudPosition>, _, cx| {
            let value = *value;
            choose
                .update(cx, |tab, cx| tab.choose_position(value, cx))
                .ok();
        })
        .build(focus, window, cx);
    let input = tab.update(cx, |tab, cx| tab.fps_input(window, cx));
    let typed = tab.downgrade();
    let (text, error) = frame.fps.clone();
    let fps_id = format!("{PREFIX}.fps");
    let fps = TextInput::new(fps_id.clone(), &input, text)
        .label(mh::FPS_LABEL)
        .placeholder(mh::FPS_PLACEHOLDER)
        .disabled(!frame.editable)
        .invalid(error.is_some())
        .on_change(move |value: String, _: &mut Window, cx: &mut App| {
            typed.update(cx, |tab, cx| tab.set_fps_text(value, cx)).ok();
        })
        .build(focus, window, cx);
    let fps_field = Field::new(fps_id, mh::FPS_LABEL)
        .help(mh::FPS_HELP)
        .status(FieldStatus {
            error: error.map(SharedString::from),
            dirty: false,
        })
        .child(fps);
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(10.0))
        .child(text_line(theme, TextRole::Eyebrow, mh::DISPLAY_SECTION))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(16.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(theme.scaled(200.0))
                        .child(Field::new(position_id, mh::POSITION_LABEL).child(position)),
                )
                .child(div().flex_1().min_w(theme.scaled(200.0)).child(fps_field)),
        )
        .into_any_element()
}

fn stats(
    tab: &Entity<MangoHudTab>,
    record: &MangoHudRecord,
    frame: &Frame,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut boxes = Vec::new();
    for stat in MangoHudStat::ALL {
        let toggle = tab.downgrade();
        boxes.push(
            Checkbox::new(format!("{PREFIX}.stat.{}", stat.id()), stat.label())
                .checked(record.stats.get(stat))
                .disabled(!frame.editable)
                .on_change(move |next, _, cx| {
                    toggle
                        .update(cx, |tab, cx| tab.set_stat(stat, next, cx))
                        .ok();
                })
                .build(focus, window, cx),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(10.0))
        .child(text_line(theme, TextRole::Eyebrow, mh::STATS_SECTION))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(16.0))
                .children(boxes),
        )
        .into_any_element()
}
