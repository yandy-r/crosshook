//! Pure rules of the profile actions: rename validation (Classic
//! `useProfileNotifications`), the profile opened after a delete and the
//! user-facing texts.

use crate::bridge::{validate_profile_name, INVALID_NAME};

/// Empty rename field.
pub const NAME_REQUIRED: &str = "Profile name cannot be empty.";

/// What the rename dialog shows for `input`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenameCheck {
    /// Renaming to this trimmed name is allowed.
    Ok(String),
    /// Unchanged: Rename stays disabled, nothing is shown.
    Unchanged,
    /// Rename stays disabled and this error shows under the field.
    Invalid(String),
}

/// Checks `input` against the current name and the saved names: empty,
/// unchanged, refused by the store (invalid file-name characters) or
/// already taken (case-insensitive, like Classic).
pub fn check_rename(input: &str, current: &str, names: &[String]) -> RenameCheck {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return RenameCheck::Invalid(NAME_REQUIRED.to_owned());
    }
    if trimmed == current.trim() {
        return RenameCheck::Unchanged;
    }
    let Ok(valid) = validate_profile_name(trimmed) else {
        return RenameCheck::Invalid(INVALID_NAME.to_owned());
    };
    let lower = valid.to_lowercase();
    let taken = names
        .iter()
        .any(|name| name.trim() != current.trim() && name.trim().to_lowercase() == lower);
    if taken {
        return RenameCheck::Invalid(name_taken(&valid));
    }
    RenameCheck::Ok(valid)
}

/// The "already exists" message for `name`.
pub fn name_taken(name: &str) -> String {
    format!("A profile named '{name}' already exists.")
}

/// The profile to open after `deleted` was removed from `names` (sorted, as
/// listed before the delete): the next one, else the previous one, else
/// none.
pub fn next_after_delete(names: &[String], deleted: &str) -> Option<String> {
    let index = names.iter().position(|name| name == deleted)?;
    names
        .get(index + 1)
        .or_else(|| index.checked_sub(1).and_then(|i| names.get(i)))
        .cloned()
}

/// The delete dialog's body.
pub fn delete_body(name: &str, has_launcher: bool) -> String {
    let mut body = format!("Delete profile ‘{name}’? This cannot be undone.");
    if has_launcher {
        body.push_str(" Its exported launcher files will also be removed.");
    }
    body
}

/// The delete dialog's confirm label.
pub fn delete_label(has_launcher: bool) -> &'static str {
    if has_launcher {
        "Delete Profile and Launcher"
    } else {
        "Delete Profile"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<String> {
        ["Alpha", "Beta", "Gamma"].map(str::to_owned).to_vec()
    }

    #[test]
    fn rename_rules_match_classic() {
        assert_eq!(
            check_rename("  ", "Alpha", &names()),
            RenameCheck::Invalid(NAME_REQUIRED.to_owned())
        );
        assert_eq!(
            check_rename(" Alpha ", "Alpha", &names()),
            RenameCheck::Unchanged
        );
        assert_eq!(
            check_rename("beta", "Alpha", &names()),
            RenameCheck::Invalid("A profile named 'beta' already exists.".to_owned())
        );
        assert_eq!(
            check_rename("a/b", "Alpha", &names()),
            RenameCheck::Invalid(INVALID_NAME.to_owned())
        );
        assert_eq!(
            check_rename(" Delta ", "Alpha", &names()),
            RenameCheck::Ok("Delta".to_owned())
        );
        // Changing only the case of the own name is allowed.
        assert_eq!(
            check_rename("ALPHA", "Alpha", &names()),
            RenameCheck::Ok("ALPHA".to_owned())
        );
    }

    #[test]
    fn delete_opens_the_next_profile_then_the_previous_one() {
        assert_eq!(
            next_after_delete(&names(), "Alpha").as_deref(),
            Some("Beta")
        );
        assert_eq!(
            next_after_delete(&names(), "Gamma").as_deref(),
            Some("Beta")
        );
        assert_eq!(next_after_delete(&["Solo".to_owned()], "Solo"), None);
        assert_eq!(next_after_delete(&names(), "Missing"), None);
    }

    #[test]
    fn the_delete_dialog_names_the_launcher_when_there_is_one() {
        assert_eq!(delete_label(true), "Delete Profile and Launcher");
        assert!(delete_body("Alpha", true).contains("launcher"));
        assert!(!delete_body("Alpha", false).contains("launcher"));
    }
}
