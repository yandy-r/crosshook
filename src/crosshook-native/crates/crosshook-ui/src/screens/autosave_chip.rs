//! The autosave status chip every autosaved surface draws: hidden while idle; "Saving
//! profile...", "Profile saved", "Failed to save" with Retry, or a warning with Resolve
//! when a conflict is open. It is a status region; a host that speaks its changes does so
//! through its own live region (the profile editor's polite announcer). The 3 s "saved"
//! hold is the autosave machine's, so the chip keeps no timer.

use crosshook_view_model::profile::autosave::{AutosaveStatus, AutosaveTone};
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{LengthToken, Theme};
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window,
};

/// Longest error detail drawn after the label.
const DETAIL_MAX: usize = 120;

/// What the chip's action does.
type Action = Box<dyn Fn(&mut Window, &mut App)>;

/// The autosave status chip of the surface whose focus ids start with `prefix`: the chip
/// is `<prefix>.autosave` and its action button [`AutosaveChip::action_id`].
pub struct AutosaveChip {
    prefix: SharedString,
    status: AutosaveStatus,
    /// A conflict is open, so a warning's action is Resolve rather than none.
    conflict: bool,
    on_retry: Option<Action>,
    on_resolve: Option<Action>,
}

impl AutosaveChip {
    /// The chip for `status`; `build` draws nothing while it is idle.
    pub fn new(prefix: impl Into<SharedString>, status: AutosaveStatus) -> Self {
        Self {
            prefix: prefix.into(),
            status,
            conflict: false,
            on_retry: None,
            on_resolve: None,
        }
    }

    /// Whether the status warns because the profile changed on disk: the chip then offers
    /// Resolve, which reopens the conflict.
    pub fn conflict(mut self, conflict: bool) -> Self {
        self.conflict = conflict;
        self
    }

    /// Runs the Retry action (a failed save). Capture the view weakly.
    pub fn on_retry(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_retry = Some(Box::new(f));
        self
    }

    /// Runs the Resolve action (an open conflict). Capture the view weakly.
    pub fn on_resolve(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_resolve = Some(Box::new(f));
        self
    }

    /// Focus id of the chip's Retry / Resolve button on the surface with id prefix `prefix`.
    pub fn action_id(prefix: &str) -> FocusId {
        FocusId::new(format!("{prefix}.autosave.action"))
    }

    /// What the chip says (and an announcer speaks): the label, with the
    /// detail after it for a failure.
    pub fn message(status: &AutosaveStatus) -> String {
        match &status.detail {
            Some(detail) if status.tone == AutosaveTone::Error => {
                format!("{}: {}", status.label, one_line(detail, DETAIL_MAX))
            }
            _ => status.label.to_owned(),
        }
    }

    /// The chip and its action, or `None` while idle. Registers the action with `focus`.
    pub fn build(
        self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        if !self.status.is_chip_visible() {
            return None;
        }
        let Self {
            prefix,
            status,
            conflict,
            on_retry,
            on_resolve,
        } = self;
        let chip = styles::tone(theme, tone(&status))
            .apply(styles::text(theme, TextRole::Caption).apply(div()))
            .id(format!("{prefix}.autosave"))
            .debug_selector(|| format!("{prefix}.autosave"))
            .border(theme.scaled(1.0))
            .rounded(theme.length(LengthToken::RadiusMd))
            .px(theme.spacing(8.0))
            .py(theme.spacing(2.0));
        let mut chip = crosshook_widgets::a11y::Region::Status.named(chip, status.label, cx);
        if let Some(detail) = &status.detail {
            chip = chip.aria_description(detail.clone());
        }
        let label = Self::message(&status);
        let action = match (status.tone, conflict) {
            (AutosaveTone::Error, _) => Some(("Retry", on_retry)),
            (AutosaveTone::Warning, true) => Some(("Resolve", on_resolve)),
            _ => None,
        };
        // An action without a callback draws no button.
        let action = action.and_then(|(label, run)| {
            run.map(|run| {
                let face = styles::button(theme, ButtonVariant::Secondary, ButtonSize::Compact)
                    .apply(div().id("button-face"), true)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(label);
                Focusable::new(
                    Self::action_id(&prefix),
                    Zone::Content,
                    A11y::new(Role::Button, label),
                    face,
                )
                .on_activate(move |window, cx| run(window, cx))
                .build(focus, window, cx)
            })
        });
        Some(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(chip.child(label))
                .children(action)
                .into_any_element(),
        )
    }
}

fn tone(status: &AutosaveStatus) -> Tone {
    match status.tone {
        AutosaveTone::Idle => Tone::Neutral,
        AutosaveTone::Success => Tone::Success,
        AutosaveTone::Warning => Tone::Warning,
        AutosaveTone::Saving => Tone::Info,
        AutosaveTone::Error => Tone::Danger,
    }
}
