//! The Optimizations tab's preset actions: choosing a bundled or saved
//! preset (with the overwrite confirmation) and "Save preset".

use crosshook_view_model::launch::options::optimizations::presets::{
    manual_preset_name, overwrite_prompt, overwrites_local_edits,
};
use crosshook_view_model::profile::autosave::AutosaveTone;
use crosshook_widgets::overlay::ConfirmSpec;

use super::*;
use crate::bridge::OptimizationPresetAction;

/// What a preset action reports: its success status and its failure label.
struct Outcome {
    success: AutosaveStatus,
    failure: &'static str,
}

fn success(label: &'static str, detail: String) -> AutosaveStatus {
    AutosaveStatus {
        tone: AutosaveTone::Success,
        label,
        detail: Some(detail),
    }
}

impl OptimizationsTab {
    /// The user chose select value `value`. A choice that would replace
    /// enabled toggles not held by a preset asks first.
    pub fn choose_preset(&mut self, value: &str, cx: &mut Context<Self>) {
        let Some(draft) = self.draft().cloned() else {
            return;
        };
        if self.extra.busy || self.switching().is_some() {
            return;
        }
        let choice = PresetChoice::of(value, &self.extra.bundled);
        let Some(target) = choice
            .target_ids(&self.extra.bundled, &draft.presets)
            .map(<[String]>::to_vec)
        else {
            let detail = format!(
                "No launch optimization preset named \"{}\" is defined in this profile.",
                value.trim()
            );
            self.set_notice(AutosaveStatus::warning("Unknown preset", Some(detail)), cx);
            return;
        };
        if !overwrites_local_edits(
            &draft.enabled_option_ids,
            &draft.active_preset,
            &draft.presets,
            &choice.key(),
            &target,
        ) {
            self.run_choice(choice, cx);
            return;
        }
        let name = choice.display_name(&self.extra.bundled);
        let Some(overlays) = self.extra.overlays.clone() else {
            self.extra.confirm = Some(choice);
            cx.notify();
            return;
        };
        let (title, message, confirm) = overwrite_prompt(&name, draft.enabled_option_ids.len());
        let spec = ConfirmSpec::new(&title, &message).confirm_label(confirm);
        let weak = cx.weak_entity();
        let opened = overlays.confirm_then(spec, cx, move |confirmed, _, cx| {
            if confirmed {
                weak.update(cx, |tab, cx| tab.run_choice(choice, cx)).ok();
            }
        });
        if opened.is_none() {
            // The overlay stack is full: ask inline instead of applying unasked.
            self.extra.confirm = Some(PresetChoice::of(value, &self.extra.bundled));
            cx.notify();
        }
    }

    /// The inline confirmation's answer.
    pub fn answer_confirm(&mut self, apply: bool, cx: &mut Context<Self>) {
        let Some(choice) = self.extra.confirm.take() else {
            return;
        };
        if apply {
            self.run_choice(choice, cx);
        } else {
            cx.notify();
        }
    }

    fn run_choice(&mut self, choice: PresetChoice, cx: &mut Context<Self>) {
        let Some(name) = self.profile().map(str::to_owned) else {
            return;
        };
        let (action, outcome) = match choice {
            PresetChoice::Bundled(preset_id) => (
                OptimizationPresetAction::Bundled { name, preset_id },
                Outcome {
                    success: success(
                        "Bundled preset applied",
                        "Preset saved under launch.presets and activated for this profile."
                            .to_owned(),
                    ),
                    failure: "Failed to apply bundled preset",
                },
            ),
            PresetChoice::Saved(key) => (
                OptimizationPresetAction::Saved { name, key },
                Outcome {
                    success: success(
                        "Saved automatically",
                        "Active optimization preset updated.".to_owned(),
                    ),
                    failure: "Failed to save",
                },
            ),
        };
        self.run_action(action, outcome, false, cx);
    }

    /// "Save preset": the toggles as a new preset named as typed, activated.
    pub fn save_manual_preset(&mut self, raw: &str, cx: &mut Context<Self>) {
        let (Some(name), Some(draft)) = (self.profile().map(str::to_owned), self.draft().cloned())
        else {
            return;
        };
        if self.extra.busy || self.switching().is_some() {
            return;
        }
        let preset_name = match manual_preset_name(raw) {
            Ok(preset_name) => preset_name,
            Err(blocked) => {
                self.set_notice(
                    AutosaveStatus::warning(blocked.label, Some(blocked.detail)),
                    cx,
                );
                return;
            }
        };
        let enabled_option_ids = self.extra.catalog.as_ref().map_or_else(
            || draft.enabled_option_ids.clone(),
            |catalog| catalog.normalize(&draft.enabled_option_ids),
        );
        let outcome = Outcome {
            success: success(
                "Preset saved",
                format!("Saved as \"{preset_name}\" and set as the active preset."),
            ),
            failure: "Failed to save preset",
        };
        let action = OptimizationPresetAction::Manual {
            name,
            preset_name,
            enabled_option_ids,
        };
        self.run_action(action, outcome, true, cx);
    }

    /// Waits for the toggles' writes to settle, then runs `action` and adopts
    /// the re-read section; `clear` empties the preset name on success.
    fn run_action(
        &mut self,
        action: OptimizationPresetAction,
        outcome: Outcome,
        clear: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = self.profile().map(str::to_owned) else {
            return;
        };
        self.extra.busy = true;
        self.dismiss_failure(cx);
        cx.notify();
        let weak = cx.weak_entity();
        let outcome = Rc::new(std::cell::RefCell::new(Some((action, outcome, clear))));
        self.settle_then(
            Rc::new(move |settled, cx| {
                let Some((action, outcome, clear)) = outcome.borrow_mut().take() else {
                    return;
                };
                // The settle can run inside this tab's own update: continue
                // once it returns.
                let weak = weak.clone();
                let name = name.clone();
                cx.defer(move |cx| {
                    weak.update(cx, |tab, cx| {
                        tab.after_settle(settled, &name, action, outcome, clear, cx);
                    })
                    .ok();
                });
            }),
            cx,
        );
    }

    fn after_settle(
        &mut self,
        settled: bool,
        name: &str,
        action: OptimizationPresetAction,
        outcome: Outcome,
        clear: bool,
        cx: &mut Context<Self>,
    ) {
        if self.profile() != Some(name) {
            self.extra.busy = false;
            cx.notify();
            return;
        }
        if !settled {
            // Classic's flush failure: the preset is not applied over toggles
            // that are not on disk.
            self.extra.busy = false;
            self.set_notice(
                AutosaveStatus::error(
                    "Failed to save",
                    Some("Save or resolve the current optimizations first.".to_owned()),
                ),
                cx,
            );
            return;
        }
        let name = name.to_owned();
        call(
            cx,
            self.port.optimization_preset(action),
            move |tab: &mut Self, result, cx| {
                tab.extra.busy = false;
                if tab.profile() != Some(name.as_str()) {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(load) => {
                        tab.adopt_load(load, true, cx);
                        if clear {
                            tab.extra.manual_name.clear();
                        }
                        tab.set_notice(outcome.success, cx);
                    }
                    Err(error) => tab.set_notice(
                        AutosaveStatus::error(outcome.failure, Some(error.message)),
                        cx,
                    ),
                }
            },
        )
        .detach();
    }
}
