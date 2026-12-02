//! The uninstall-plan confirmation: the plan the service returned, in a destructive confirm
//! dialog (focus opens on Cancel; Confirm arms after a short delay). Nothing is removed until
//! the user confirms explicitly, also when the plan has no warnings.

use crosshook_view_model::proton_manager::{InstalledTool, UninstallPlan};
use crosshook_widgets::overlay::ConfirmSpec;

/// The Confirm button's label.
pub const CONFIRM_LABEL: &str = "Uninstall";

/// The dialog for removing `tool` per `plan`.
pub fn spec(tool: &InstalledTool, plan: &UninstallPlan) -> ConfirmSpec {
    ConfirmSpec::destructive(
        &format!("Uninstall {}?", tool.name),
        &body(tool, plan),
        CONFIRM_LABEL,
    )
}

/// The plan as text: what is deleted, and which Steam apps still use the tool.
pub fn body(tool: &InstalledTool, plan: &UninstallPlan) -> String {
    let target = if tool.display.is_empty() {
        tool.name.clone()
    } else {
        tool.display.clone()
    };
    let warning = if plan.conflicting_app_ids.is_empty() {
        "No Steam app is mapped to this version.".to_owned()
    } else {
        format!(
            "Steam app IDs {} still use this version; their launches may break until another \
             Proton version is selected in Steam.",
            plan.conflicting_app_ids.join(", ")
        )
    };
    format!("This permanently deletes {target}. {warning} This cannot be undone.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool() -> InstalledTool {
        InstalledTool {
            name: "GE-Proton9-1".into(),
            path: "/home/u/.steam/root/compatibilitytools.d/GE-Proton9-1".into(),
            display: "~/.steam/root/compatibilitytools.d/GE-Proton9-1".into(),
            is_official: false,
        }
    }

    #[test]
    fn the_plan_names_what_is_deleted_and_who_still_uses_it() {
        let plan = UninstallPlan {
            conflicting_app_ids: vec!["620".into(), "730".into()],
        };
        let spec = spec(&tool(), &plan);
        assert!(spec.destructive);
        assert_eq!(spec.confirm_label, CONFIRM_LABEL);
        assert!(spec
            .body
            .contains("~/.steam/root/compatibilitytools.d/GE-Proton9-1"));
        assert!(spec.body.contains("Steam app IDs 620, 730"));
        assert!(!spec.body.contains("/home/u"), "home is shown as ~");
        let quiet = body(&tool(), &UninstallPlan::default());
        assert!(quiet.contains("No Steam app is mapped"));
    }
}
