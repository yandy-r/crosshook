//! Identity section: profile name, game name and game executable
//! (`ProfileIdentitySection.tsx`, `GameSection.tsx`).

use super::super::fields::ProfileField;

/// Identity values as the inputs hold them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IdentityDraft {
    /// Profile name (the TOML file name); trimmed on save.
    pub name: String,
    /// `game.name`.
    pub game_name: String,
    /// `game.executable_path`.
    pub executable_path: String,
}

impl IdentityDraft {
    /// Text of `field`, or `None` when it is not an identity text field.
    pub fn text(&self, field: ProfileField) -> Option<&str> {
        Some(match field {
            ProfileField::ProfileName => &self.name,
            ProfileField::GameName => &self.game_name,
            ProfileField::ExecutablePath => &self.executable_path,
            _ => return None,
        })
    }

    /// Mutable text of `field`, or `None` when it is not an identity text field.
    pub fn text_mut(&mut self, field: ProfileField) -> Option<&mut String> {
        Some(match field {
            ProfileField::ProfileName => &mut self.name,
            ProfileField::GameName => &mut self.game_name,
            ProfileField::ExecutablePath => &mut self.executable_path,
            _ => return None,
        })
    }
}

/// Parent directory of `path` as Classic's `parentDirectory` computes it:
/// trimmed, `\` turned into `/`, cut at the last `/`; empty when the only
/// `/` is the first character or there is none.
pub fn parent_directory(path: &str) -> String {
    let normalized = path.trim().replace('\\', "/");
    match normalized.rfind('/') {
        Some(index) if index > 0 => normalized[..index].to_owned(),
        _ => String::new(),
    }
}

/// The working directory after the executable changes from `previous_exe`
/// to `next_exe` (Classic `updateGameExecutablePath`): it follows the
/// executable's directory while it is empty or still equal to the old
/// executable's directory, and is kept otherwise.
pub fn derived_working_directory(previous_exe: &str, next_exe: &str, current: &str) -> String {
    let trimmed = current.trim();
    if trimmed.is_empty() || trimmed == parent_directory(previous_exe) {
        parent_directory(next_exe)
    } else {
        current.to_owned()
    }
}
