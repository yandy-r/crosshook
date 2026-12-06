//! The Trainer tab's Version section (M4-15): the version badge, the
//! snapshot detail with Copy, the manual trainer version and "Mark as
//! verified", over [`VersionPanel`].
//!
//! Parity oracle: Classic `TrainerVersionSetField.tsx`, the "Mark as
//! verified" action of `HeroProfileActionsBar.tsx` and the version cell of
//! `HealthDashboardPage.tsx`. The badge follows the stored snapshot status,
//! as Classic's health metadata does, so acknowledging clears it at once.
//! Refreshes are event-driven (the hero forwards profile changes, game
//! exits, the startup version scan and resyncs); nothing polls.

use std::rc::Rc;

use crosshook_view_model::version::{
    or_dash, VersionBadge, VersionIntent, VersionPanel, MAX_TRAINER_VERSION_CHARS,
};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Field, FieldStatus, TextInput, TextInputState};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::overlay::{Overlays, ToastSpec};
use crosshook_widgets::parts::alert_line;
use crosshook_widgets::theme::styles::{ButtonVariant, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::super::header::chip;
use super::super::{button, kv, muted, safe, section};
use super::view::fid;
use crate::bridge::{dispatch_observed, VersionEffects, VersionPort};
use crate::platform::clipboard::{Clipboard, CopyOutcome, COPY_RETRY};

/// Longest untrusted value shown on one line (build ids, hashes, versions).
const VALUE_MAX: usize = 96;

/// The status row: the badge chip and its kind text, one named Status node.
const STATUS_ID: &str = "hero.trainer.version.status";

/// The section's state: the panel view-model and its effect runner.
pub struct TrainerVersion {
    vm: VersionPanel,
    port: Option<Rc<dyn VersionPort>>,
    runner: Option<Rc<VersionEffects>>,
    clipboard: Option<Rc<dyn Clipboard>>,
    copy_unconfirmed: bool,
    input: Option<Entity<TextInputState>>,
    /// The window's overlays, for the acknowledge failure toast.
    overlays: Option<Overlays>,
    /// Told the profile after a successful set or acknowledge, so screens that keep
    /// version status (Health) re-read it.
    on_written: Option<Rc<dyn Fn(String, &mut App)>>,
}

impl TrainerVersion {
    /// A section over `port`; `None` hides it (no backend).
    pub fn new(port: Option<Rc<dyn VersionPort>>, clipboard: Option<Rc<dyn Clipboard>>) -> Self {
        let runner = port.clone().map(|port| Rc::new(VersionEffects::new(port)));
        Self {
            vm: VersionPanel::default(),
            port,
            runner,
            clipboard,
            copy_unconfirmed: false,
            input: None,
            overlays: None,
            on_written: None,
        }
    }

    /// The panel state (tests and the view).
    pub fn panel(&self) -> &VersionPanel {
        &self.vm
    }

    /// Gives the section the window's overlays (failure toasts).
    pub fn set_overlays(&mut self, overlays: Overlays) {
        self.overlays = Some(overlays);
    }

    /// Sets the callback told about successful version writes.
    pub fn set_on_written(&mut self, on_written: Rc<dyn Fn(String, &mut App)>) {
        self.on_written = Some(on_written);
    }

    /// Reports a write the panel just made, then raises a failure it reported.
    fn after_reduce(&mut self, cx: &mut Context<Self>) {
        if let (Some(profile), Some(on_written)) = (self.vm.take_written(), self.on_written.clone())
        {
            on_written(profile, cx);
        }
        self.raise_alert(cx);
    }

    /// Raises a failure the panel reported as an error toast (sticky; Classic's alert).
    fn raise_alert(&mut self, cx: &mut Context<Self>) {
        if let (Some(alert), Some(overlays)) = (self.vm.take_alert(), &self.overlays) {
            overlays.toast(ToastSpec::error(alert), cx);
        }
    }

    /// Reduces `intent` and runs its effects.
    pub fn send(&mut self, intent: VersionIntent, cx: &mut Context<Self>) {
        match self.runner.clone() {
            Some(runner) => dispatch_observed(
                self,
                intent,
                |s: &mut Self| &mut s.vm,
                Self::after_reduce,
                &runner,
                cx,
            ),
            None => {
                self.vm.reduce(intent);
                cx.notify();
            }
        }
    }

    /// Shows `profile` (the hero's active profile).
    pub fn show(&mut self, profile: &str, cx: &mut Context<Self>) {
        let Some(port) = &self.port else {
            return;
        };
        let metadata_available = port.metadata_available();
        if self.vm.profile() != Some(profile) {
            self.copy_unconfirmed = false;
        }
        self.send(
            VersionIntent::Show {
                profile: profile.to_owned(),
                metadata_available,
            },
            cx,
        );
    }

    /// Re-checks the shown profile (an app event may have changed it).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.send(VersionIntent::Refresh, cx);
    }

    /// Requests a copy of the snapshot details and reports an unconfirmed write.
    pub fn copy_details(&mut self, cx: &mut Context<Self>) {
        let (Some(clipboard), Some(check), Some(profile)) =
            (&self.clipboard, self.vm.check(), self.vm.profile())
        else {
            return;
        };
        // The values are untrusted (manifests, legacy rows): one clean line each.
        let text = check
            .details_text(profile)
            .lines()
            .map(|line| safe(line, 300))
            .collect::<Vec<_>>()
            .join("\n");
        self.copy_unconfirmed = clipboard.copy_text(&text, cx) == CopyOutcome::Unconfirmed;
        cx.notify();
    }

    fn ensure_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.input.is_none() {
            self.input = Some(cx.new(|cx| TextInputState::new(window, cx)));
        }
    }
}

/// The badge tone of a badge kind.
fn tone(badge: VersionBadge) -> Tone {
    match badge {
        VersionBadge::Match => Tone::Success,
        VersionBadge::Mismatch => Tone::Warning,
        VersionBadge::Unknown => Tone::Neutral,
    }
}

/// The Version section, or `None` without a version backend.
pub(super) fn version_section(
    entity: &Entity<TrainerVersion>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    entity.update(cx, |section, cx| section.ensure_input(window, cx));
    let section_state = entity.read(cx);
    section_state.port.as_ref()?;
    let vm = section_state.vm.clone();
    let input_state = section_state.input.clone()?;
    let can_copy = section_state.clipboard.is_some() && vm.check().is_some();
    let copy_unconfirmed = section_state.copy_unconfirmed;
    let disabled_reason = vm.disabled_reason();

    let mut card = section(theme, "Version");
    let mut status_row = div()
        .id(STATUS_ID)
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(8.0));
    if let Some(status) = vm.status() {
        let badge = status.badge();
        // gpui exposes no plain text: the chip and its kind text are one named Status node, so
        // a screen reader reads them (YAN-3080).
        status_row = status_row
            .role(gpui::Role::Status)
            .aria_label(format!("{}: {}", status.label(), badge.label()))
            .child(
                chip(theme, tone(badge), status.label()).debug_selector(move || {
                    format!("hero.trainer.version.badge:{}", status.label())
                }),
            )
            .child(muted(theme, badge.label()));
    }
    if vm.refreshing() {
        status_row = status_row.child(muted(theme, "Checking…"));
    }
    #[cfg(any(test, feature = "test-support"))]
    crosshook_widgets::a11y::snapshot::record_element(
        STATUS_ID.to_owned(),
        None,
        &status_row,
        false,
        cx,
    );
    card = card.child(status_row);

    if let Some(reason) = disabled_reason {
        card = card.child(muted(theme, reason));
    } else if vm.loading() {
        card = card.child(muted(theme, "Checking version status…"));
    } else if let Some(error) = vm.check_error() {
        card = card.child(muted(theme, safe(error, 200)));
    }

    if let Some(check) = vm.check() {
        card = card.child(kv(
            theme,
            "Current game build",
            safe(or_dash(check.current_build_id.as_deref()), VALUE_MAX),
            true,
        ));
        match &check.snapshot {
            Some(snapshot) => {
                card = card
                    .child(kv(
                        theme,
                        "Recorded game build",
                        safe(or_dash(snapshot.steam_build_id.as_deref()), VALUE_MAX),
                        true,
                    ))
                    .child(kv(
                        theme,
                        "Trainer version",
                        safe(or_dash(snapshot.trainer_version.as_deref()), VALUE_MAX),
                        false,
                    ))
                    .child(kv(
                        theme,
                        "Trainer SHA-256",
                        safe(or_dash(snapshot.trainer_file_hash.as_deref()), VALUE_MAX),
                        true,
                    ))
                    .child(kv(
                        theme,
                        "Recorded",
                        safe(&snapshot.checked_at, VALUE_MAX),
                        false,
                    ));
            }
            None => {
                card = card.child(muted(
                    theme,
                    "No version snapshot yet. Launching the game records one.",
                ));
            }
        }
        if let Some(change) = check.unrecorded_change() {
            card = card.child(muted(
                theme,
                format!(
                    "Live check: {} compared with this snapshot. Launching the game records a new snapshot.",
                    change.label()
                ),
            ));
        }
    }

    let acknowledge = fid("version.acknowledge");
    let copy = fid("version.copy");
    let current = focus.zones().focused();
    let after_acknowledge = current == Some(&acknowledge) && !vm.shows_acknowledge();
    let after_set = current == Some(&fid("version.set")) && !vm.setting() && !vm.can_submit();
    if after_acknowledge || after_set {
        let target = if can_copy && (after_acknowledge || disabled_reason.is_some()) {
            Some(copy.clone())
        } else {
            disabled_reason.is_none().then(|| fid("version.input"))
        };
        if let Some(target) = target {
            focus.request_focus_and_reveal(target);
            window.defer(cx, |window, _| window.refresh());
        }
    }
    let mut actions = div().flex().flex_wrap().gap(theme.spacing(8.0));
    if vm.shows_acknowledge() {
        let weak = entity.downgrade();
        let label = if vm.acknowledging() {
            "Marking…"
        } else {
            "Mark as verified"
        };
        let control = button(
            theme,
            acknowledge,
            label,
            Some(Icon::ShieldCheck),
            ButtonVariant::Primary,
            move |_, cx| {
                weak.update(cx, |s, cx| s.send(VersionIntent::Acknowledge, cx))
                    .ok();
            },
        )
        .disabled(vm.acknowledging())
        .keep_focus_while_disabled()
        .description("Confirm the trainer still works with this game version.".into());
        actions = actions.child(control.build(focus, window, cx));
    }
    if can_copy {
        let weak = entity.downgrade();
        let copy = button(
            theme,
            copy,
            "Copy details",
            None,
            ButtonVariant::Secondary,
            move |_, cx| {
                weak.update(cx, TrainerVersion::copy_details).ok();
            },
        );
        actions = actions.child(copy.build(focus, window, cx));
    }
    card = card.child(actions);
    if can_copy && copy_unconfirmed {
        card = card.child(alert_line(
            theme,
            "hero.trainer.version.copy-status",
            COPY_RETRY,
        ));
    }
    if let Some(error) = vm.acknowledge_error() {
        card = card.child(muted(theme, error.to_owned()));
    }

    card = card.child(set_version_field(
        entity,
        &vm,
        &input_state,
        theme,
        focus,
        window,
        cx,
    ));
    if let Some(notice) = vm.notice() {
        card = card.child(muted(theme, notice));
    }
    Some(card.into_any_element())
}

fn set_version_field(
    entity: &Entity<TrainerVersion>,
    vm: &VersionPanel,
    input_state: &Entity<TextInputState>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let disabled = vm.disabled_reason().is_some() || vm.setting();
    let status = FieldStatus {
        error: vm.input_error().map(|e| safe(e, 200).into()),
        dirty: false,
    };
    let input = {
        let change = entity.downgrade();
        let submit = entity.downgrade();
        TextInput::new(
            fid("version.input").as_str().to_owned(),
            input_state,
            vm.input().to_owned(),
        )
        .label("Set Trainer Version")
        .placeholder("e.g. v1.0.2 or 2024.01.15")
        .disabled(disabled)
        .invalid(status.invalid())
        .on_change(move |value, _, cx| {
            change
                .update(cx, |s, cx| s.send(VersionIntent::InputChanged(value), cx))
                .ok();
        })
        .on_submit(move |_, cx| {
            submit
                .update(cx, |s, cx| s.send(VersionIntent::Submit, cx))
                .ok();
        })
        .build(focus, window, cx)
    };
    let set = {
        let weak = entity.downgrade();
        let mut control = button(
            theme,
            fid("version.set"),
            if vm.setting() { "Saving…" } else { "Set" },
            None,
            ButtonVariant::Secondary,
            move |_, cx| {
                weak.update(cx, |s, cx| s.send(VersionIntent::Submit, cx))
                    .ok();
            },
        )
        .disabled(!vm.can_submit());
        if vm.setting() {
            control = control.keep_focus_while_disabled();
        }
        if let Some(reason) = vm.disabled_reason() {
            control = control.description(reason.into());
        }
        control.build(focus, window, cx)
    };
    Field::new(fid("version.input").as_str().to_owned(), "Set Trainer Version")
        .help(format!(
            "Manually record the trainer version when it cannot be auto-detected (up to {MAX_TRAINER_VERSION_CHARS} characters)."
        ))
        .status(status)
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(div().flex_1().min_w_0().child(input))
                .child(set),
        )
        .into_any_element()
}
