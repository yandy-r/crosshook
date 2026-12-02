//! The install screen's required-field gate: Classic
//! `evaluateInstallRequiredFields`, the wizard review gate
//! (`components/wizard/wizardValidation.ts`) plus the installer, with the
//! game executable always satisfied because it is confirmed after the
//! install, never before it.
//!
//! The gate complements the backend's validation and never replaces it: it
//! only checks that required inputs hold something other than whitespace, so
//! the Install button can be disabled (and name its first missing field)
//! without a service call.

use crate::launch::LaunchMethod;

use super::InstallField;

/// One required-field check (Classic `WizardRequiredField`), with the form
/// field that satisfies it so the screen can focus that input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequiredField {
    /// Classic's DOM id, kept for the disabled button's description.
    pub id: &'static str,
    /// The field's label as the hint names it.
    pub label: &'static str,
    /// The form field that satisfies the check.
    pub field: InstallField,
    /// Whether the field holds something other than whitespace.
    pub is_satisfied: bool,
}

/// The gate's answer: every check in display order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequiredFields {
    fields: Vec<RequiredField>,
}

impl RequiredFields {
    /// The checks, in display order (Classic's `fields`).
    #[must_use]
    pub fn fields(&self) -> &[RequiredField] {
        &self.fields
    }

    /// Whether every check is satisfied (Classic `isReady`).
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.fields.iter().all(|field| field.is_satisfied)
    }

    /// The id of the first missing check (Classic `firstMissingId`).
    #[must_use]
    pub fn first_missing_id(&self) -> Option<&'static str> {
        self.first_missing().map(|field| field.id)
    }

    /// The first missing check.
    #[must_use]
    pub fn first_missing(&self) -> Option<&RequiredField> {
        self.fields.iter().find(|field| !field.is_satisfied)
    }

    /// The hint under the actions (Classic `installRequiredHintId`); empty
    /// once the gate is ready.
    #[must_use]
    pub fn hint(&self) -> String {
        match self.first_missing() {
            Some(field) => format!("Complete required fields (first missing: {}).", field.label),
            None if self.is_ready() => String::new(),
            None => "Complete required fields before installing.".to_owned(),
        }
    }
}

/// The form values the gate reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallRequiredArgs<'a> {
    /// The profile name.
    pub profile_name: &'a str,
    /// The game's display name.
    pub game_name: &'a str,
    /// The resolved runner method.
    pub launch_method: LaunchMethod,
    /// The Proton script.
    pub proton_path: &'a str,
    /// The prefix (the Steam compatdata path under `steam_applaunch`).
    pub prefix_path: &'a str,
    /// The Steam App ID.
    pub steam_app_id: &'a str,
    /// The installer media.
    pub installer_path: &'a str,
}

/// Classic `evaluateInstallRequiredFields`.
///
/// Always required: profile name, game name and installer. `steam_applaunch`
/// adds the Steam App ID, the compatdata path and the Proton path;
/// `proton_run` the prefix and the Proton path (the Steam App ID is
/// optional there); `native` nothing more. The game executable and the
/// runner method are reported as satisfied.
#[must_use]
pub fn evaluate_install_required_fields(args: InstallRequiredArgs<'_>) -> RequiredFields {
    let not_blank = |value: &str| !value.trim().is_empty();
    let check = |id, label, field, is_satisfied| RequiredField {
        id,
        label,
        field,
        is_satisfied,
    };
    let mut fields = vec![
        check(
            "profile-name",
            "Profile name",
            InstallField::ProfileName,
            not_blank(args.profile_name),
        ),
        check(
            "game-name",
            "Game name",
            InstallField::DisplayName,
            not_blank(args.game_name),
        ),
        // Confirmed after the install, never required before it.
        check(
            "game-executable-path",
            "Game executable path",
            InstallField::InstalledGameExecutablePath,
            true,
        ),
        // The backend resolves an empty method to `proton_run`.
        check(
            "runner-method",
            "Runner method",
            InstallField::RunnerMethod,
            true,
        ),
    ];
    match args.launch_method {
        LaunchMethod::SteamApplaunch => {
            fields.push(check(
                "steam-app-id",
                "Steam App ID",
                InstallField::SteamAppId,
                not_blank(args.steam_app_id),
            ));
            fields.push(check(
                "steam-compatdata-path",
                "Steam prefix (compatdata) path",
                InstallField::PrefixPath,
                not_blank(args.prefix_path),
            ));
            fields.push(check(
                "steam-proton-path",
                "Proton path",
                InstallField::ProtonPath,
                not_blank(args.proton_path),
            ));
        }
        LaunchMethod::ProtonRun => {
            fields.push(check(
                "runtime-prefix-path",
                "Proton prefix path",
                InstallField::PrefixPath,
                not_blank(args.prefix_path),
            ));
            fields.push(check(
                "runtime-proton-path",
                "Proton path",
                InstallField::ProtonPath,
                not_blank(args.proton_path),
            ));
        }
        LaunchMethod::Native => {}
    }
    fields.push(check(
        "installer-path",
        "Installer EXE",
        InstallField::InstallerPath,
        not_blank(args.installer_path),
    ));
    RequiredFields { fields }
}
