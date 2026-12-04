use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::bridge::hero_mods::{
    DetectedModCandidate, DetectionScanReport, ModProvenance, ProfileModInput,
};
use crosshook_widgets::focus::{A11y, Role};
use crosshook_widgets::overlay::{DismissPolicy, ModalId, ModalSpec};
use crosshook_widgets::theme::styles::ButtonVariant;
use crosshook_widgets::theme::Theme;
use gpui::{
    div, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _,
};

use crate::screens::profiles::dialogs;

use super::{category_label, ModsPanel};
use crate::bridge::call;
use crate::screens::hero::safe;

const TITLE: &str = "Review detected mods";

struct ReviewState {
    selected: Vec<bool>,
    registered: Vec<bool>,
    failures: HashMap<usize, String>,
    error: Option<String>,
    pending: bool,
}

impl ModsPanel {
    pub(super) fn open_review(&mut self, report: DetectionScanReport, cx: &mut Context<Self>) {
        let Some(overlays) = self.overlays.clone() else {
            return;
        };
        let registered: Vec<_> = report
            .candidates
            .iter()
            .map(|candidate| candidate.already_registered)
            .collect();
        let review = Rc::new(RefCell::new(ReviewState {
            selected: registered.iter().map(|registered| !registered).collect(),
            registered,
            failures: HashMap::new(),
            error: None,
            pending: false,
        }));
        let weak = cx.weak_entity();
        let dismiss = weak.clone();
        let request = weak.clone();
        let dismissal_state = review.clone();
        let spec = ModalSpec::new(TITLE)
            .dismiss(DismissPolicy::DIALOG)
            .initial_focus("cancel")
            .on_dismiss_request(move |_, _, cx| {
                if !dismissal_state.borrow().pending {
                    request.update(cx, |panel, cx| panel.close_review(cx)).ok();
                }
            })
            .on_dismiss(move |id, _, _, cx| {
                dismiss
                    .update(cx, |panel, cx| {
                        if panel.modal == Some(id) {
                            panel.modal = None;
                            cx.notify();
                        }
                    })
                    .ok();
            });
        let weak_overlays = overlays.downgrade();
        let scroll = ScrollHandle::new();
        self.modal = overlays.open_modal(
            spec,
            move |modal, focus, window, cx| {
                let theme = Theme::global(cx).clone();
                let prefix = modal.focus_id("candidate-").as_str().to_owned();
                focus.track_scroll_on_layer(&scroll, modal.layer, move |id| {
                    id.as_str().starts_with(&prefix)
                });
                let state = review.borrow();
                let mut body = Vec::new();
                if let Some(error) = &state.error {
                    body.push(dialogs::paragraph(&theme, safe(error, 300)));
                }
                if report.truncated {
                    body.push(dialogs::paragraph(
                        &theme,
                        "Scan stopped at the entry limit. Register any missing mods manually.",
                    ));
                }
                if report.candidates.is_empty() {
                    body.push(dialogs::paragraph(
                        &theme,
                        "No known mod artifacts were found in the game directory.",
                    ));
                }

                let rows = report
                    .candidates
                    .iter()
                    .enumerate()
                    .map(|(index, candidate)| {
                        let name = safe(&candidate.suggested_name, 160);
                        let checked = state.selected[index];
                        let status = if state.registered[index] {
                            "Already registered"
                        } else if checked {
                            "Selected"
                        } else {
                            "Skipped"
                        };
                        let selection = review.clone();
                        let button = dialogs::button_described(
                            modal,
                            focus,
                            &format!("candidate-{index}"),
                            &format!("{name} · {status}"),
                            A11y::new(Role::Checkbox, format!("{name}, {status}")).checked(checked),
                            if checked {
                                ButtonVariant::Primary
                            } else {
                                ButtonVariant::Secondary
                            },
                            !state.registered[index] && !state.pending,
                            move |window, _| {
                                let mut state = selection.borrow_mut();
                                if !state.pending {
                                    state.selected[index] = !state.selected[index];
                                    window.refresh();
                                }
                            },
                            window,
                            cx,
                        );
                        div()
                            .child(button)
                            .children(
                                state
                                    .failures
                                    .get(&index)
                                    .map(|error| dialogs::paragraph(&theme, safe(error, 300))),
                            )
                            .child(dialogs::paragraph(
                                &theme,
                                format!(
                                    "{} · {}",
                                    category_label(candidate.category),
                                    safe(&candidate.matched_paths.join(", "), 500)
                                ),
                            ))
                    })
                    .collect::<Vec<_>>();
                body.push(
                    div()
                        .id("detected-mods")
                        .max_h(theme.scaled(250.0))
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .flex()
                        .flex_col()
                        .gap(theme.spacing(8.0))
                        .children(rows)
                        .into_any_element(),
                );

                let id = modal.id;
                let close = weak_overlays.clone();
                let cancel = dialogs::button(
                    modal,
                    focus,
                    "cancel",
                    "Cancel",
                    ButtonVariant::Secondary,
                    !state.pending,
                    move |_, cx| {
                        if let Some(overlays) = close.upgrade() {
                            overlays.close(id, cx);
                        }
                    },
                    window,
                    cx,
                );
                let inputs = report
                    .candidates
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| state.selected[*index] && !state.registered[*index])
                    .map(|(index, candidate)| (index, candidate_input(candidate)))
                    .collect::<Vec<_>>();
                let register = weak.clone();
                let submission = review.clone();
                let confirm = dialogs::button(
                    modal,
                    focus,
                    "register",
                    &if state.pending {
                        "Registering…".into()
                    } else {
                        format!("Register {} selected", inputs.len())
                    },
                    ButtonVariant::Primary,
                    !inputs.is_empty() && !state.pending,
                    move |_, cx| {
                        register
                            .update(cx, |panel, cx| {
                                panel.register(id, submission.clone(), inputs.clone(), cx);
                            })
                            .ok();
                    },
                    window,
                    cx,
                );
                dialogs::frame(&theme, TITLE, body, vec![cancel, confirm])
            },
            cx,
        );
        if self.modal.is_none() {
            self.errors.push(
                "Could not open the detection review. Close another dialog and scan again.".into(),
            );
        }
    }

    fn register(
        &mut self,
        id: ModalId,
        review: Rc<RefCell<ReviewState>>,
        inputs: Vec<(usize, ProfileModInput)>,
        cx: &mut Context<Self>,
    ) {
        if !self.ready() || self.modal != Some(id) || inputs.is_empty() {
            return;
        }
        let Some(profile) = self.profile.clone() else {
            return;
        };
        let indices: Vec<_> = inputs.iter().map(|(index, _)| *index).collect();
        {
            let mut state = review.borrow_mut();
            state.pending = true;
            state.failures.clear();
            state.error = None;
        }
        self.writing = Some(profile.clone());
        call(
            cx,
            self.port.register(profile.clone(), inputs),
            move |panel, result, cx| {
                panel.writing = None;
                if panel.modal == Some(id) {
                    let mut state = review.borrow_mut();
                    state.pending = false;
                    match result {
                        Ok(failures) if failures.is_empty() => panel.close_review(cx),
                        Ok(failures) => {
                            state.failures = failures.into_iter().collect();
                            state.selected.fill(false);
                            for index in indices {
                                let failed = state.failures.contains_key(&index);
                                state.registered[index] = !failed;
                                state.selected[index] = failed;
                            }
                        }
                        Err(error) => state.error = Some(error.message),
                    }
                }
                if panel.profile.as_ref() == Some(&profile) {
                    panel.reload(cx);
                }
                cx.notify();
            },
        )
        .detach();
        cx.notify();
    }
}

fn candidate_input(candidate: &DetectedModCandidate) -> ProfileModInput {
    ProfileModInput {
        name: candidate.suggested_name.clone(),
        category: candidate.category,
        paths: candidate.matched_paths.clone(),
        enabled: true,
        source_url: None,
        provenance: ModProvenance::Detected,
    }
}
