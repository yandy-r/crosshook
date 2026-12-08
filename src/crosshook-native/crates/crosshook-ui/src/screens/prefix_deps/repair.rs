//! Presentation of the Windows-version journal and the prefix lock.

use crosshook_view_model::launch::{RepairPrompt, RepairProtonSource};
use crosshook_view_model::prefix_deps::{Action, Recovery};
use crosshook_widgets::a11y::Region;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::ColorToken;
use gpui::{div, Div, InteractiveElement as _, ParentElement as _, Styled as _};

use super::panel::Panel;

impl Panel<'_> {
    pub(super) fn repair(&mut self) -> Option<Div> {
        let model = self.model();
        if model.active() == Some(&Action::Repair) {
            return Some(self.caption("Restoring and verifying the prefix’s Windows version…"));
        }
        if model.busy() {
            const BUSY: &str = "Prefix busy. A job is using this prefix.";
            return Some(div().child(Region::Status.named(
                self.caption(BUSY).id("prefix-deps.busy"),
                BUSY,
                self.cx,
            )));
        }

        if let Some(prompt) = model.repair_prompt() {
            let detail = model
                .snapshot()
                .repair
                .as_ref()
                .and_then(|status| status.last_error.as_deref())
                .map(|error| one_line(error, 240));
            let proton = model
                .snapshot()
                .repair
                .as_ref()
                .and_then(|status| status.repair_proton.as_ref())
                .map(|proton| {
                    let notice = proton.notice();
                    if proton.source == RepairProtonSource::Missing {
                        self.message(notice, ColorToken::Danger)
                    } else {
                        self.caption(notice)
                    }
                    .id("prefix-deps.repair-proton")
                });
            let (message, label) = match prompt {
                RepairPrompt::Restore => (
                    "A previous install left Windows-version recovery pending.",
                    "Restore Windows Version",
                ),
                RepairPrompt::Retry => (
                    "The previous Windows-version restore failed.",
                    "Retry Windows Version Restore",
                ),
            };
            let action = self.action("repair", label, Action::Repair);
            return Some(
                div().flex().flex_col().gap(self.theme.spacing(6.0))
                    .child(self.message("Prefix repair required", ColorToken::Danger))
                    .child(self.caption(message))
                    .child(self.caption("Restore the recorded Windows version before launching the game or trainer or installing more dependencies."))
                    .children(detail.map(|detail| self.caption(detail)))
                    .children(proton)
                    // A row, so the button keeps its content width in the column.
                    .child(div().flex().child(action)),
            );
        }

        if model.repair_cleared() {
            return Some(self.caption("Windows version restored and the repair record cleared."));
        }

        match model.snapshot().recovery.as_ref()? {
            Recovery::Restored => Some(self.caption("CrossHook restored and verified the Windows version and cleared the recovery record.")),
            Recovery::Failed(detail) => Some(self.message(
                detail.as_deref().map_or_else(
                    || "Automatic Windows-version recovery failed.".to_owned(),
                    |detail| format!("Automatic Windows-version recovery failed. {}", one_line(detail, 240)),
                ),
                ColorToken::Danger,
            )),
        }
    }
}
