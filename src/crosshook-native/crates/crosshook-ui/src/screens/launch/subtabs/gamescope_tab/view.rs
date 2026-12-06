//! The Gamescope sub-tab's section (see `super`): Classic's header with the
//! chip, the conflict choice, a load error or the switching notice, then the
//! shared [`GamescopeForm`] over the tab's draft.
//!
//! Parity oracle: React `GamescopeTabContent.tsx`.

use std::rc::Rc;

use crosshook_view_model::launch::options::gamescope as gs;
use crosshook_view_model::launch::options::GamescopeEdit;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::theme::Theme;
use gpui::{AnyElement, App, Entity, Window};

use super::GamescopeTab;
use crate::screens::launch::subtabs::gamescope_form::GamescopeForm;
use crate::screens::launch::subtabs::section::{alert_line, conflict_choice, status_line, Section};

/// Focus id prefix of the tab's controls.
pub const PREFIX: &str = "launch.options.gamescope";

/// The Gamescope section, with `chip` in the header's actions slot.
pub(crate) fn build(
    tab: &Entity<GamescopeTab>,
    chip: Option<AnyElement>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let weak = tab.downgrade();
    let mut section =
        Section::new("launch.options.gamescope.section", gs::EYEBROW, gs::TITLE).actions(chip);
    let (conflict, load_error, switching, record) = {
        let tab = tab.read(cx);
        (
            tab.conflict(),
            tab.load_error().map(str::to_owned),
            tab.switching_notice(),
            tab.draft().cloned(),
        )
    };
    if conflict {
        let resolve = weak.clone();
        section = section.body(conflict_choice(
            theme,
            PREFIX,
            "This profile changed outside CrossHook while you edited its gamescope config. Keep your changes or reload the file.",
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
    if let Some(error) = &load_error {
        section = section.body(alert_line(
            theme,
            "launch.options.gamescope.error",
            &crosshook_widgets::text::one_line(error, 240),
            cx,
        ));
    }
    if let Some(switching) = &switching {
        return section
            .body(status_line(
                theme,
                "launch.options.gamescope.switching",
                &crosshook_widgets::text::one_line(switching, 240),
                cx,
            ))
            .build(theme);
    }
    let Some(record) = record else {
        if load_error.is_none() {
            section = section.body(status_line(
                theme,
                "launch.options.gamescope.loading",
                "Loading gamescope config…",
                cx,
            ));
        }
        return section.build(theme);
    };
    let controls = tab.update(cx, |tab, cx| tab.controls(window, cx));
    let sections = tab.update(cx, |tab, _| tab.sections(&record));
    let (edit, toggle, copy, open) = (weak.clone(), weak.clone(), weak.clone(), weak);
    let form = {
        let tab = tab.read(cx);
        GamescopeForm {
            prefix: PREFIX.into(),
            record,
            texts: tab.texts(),
            gate: tab.gate(),
            inside_session: tab.inside_session(),
            body_editable: tab.body_editable(),
            enable_hint: None,
            derived_notice: None,
            controls,
            sections,
            on_edit: Rc::new(move |change: GamescopeEdit, cx: &mut App| {
                edit.update(cx, |tab, cx| tab.apply(change, cx)).ok();
            }),
            on_section: Rc::new(move |section, open, cx: &mut App| {
                toggle
                    .update(cx, |tab, cx| tab.set_section(section, open, cx))
                    .ok();
            }),
            on_copy_install: Rc::new(move |cx: &mut App| {
                copy.update(cx, GamescopeTab::copy_install_command).ok();
            }),
            on_open_docs: tab.can_open_docs().then(|| {
                Rc::new(move |cx: &mut App| {
                    open.update(cx, GamescopeTab::open_docs).ok();
                }) as Rc<dyn Fn(&mut App)>
            }),
        }
    };
    section
        .body(form.build(theme, focus, window, cx))
        .build(theme)
}
