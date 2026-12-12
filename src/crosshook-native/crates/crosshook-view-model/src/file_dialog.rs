//! Decisions for a typed-path dialog after the bridge resolves the path.

use std::path::PathBuf;

use crate::ViewModel;

/// Whether a save can replace an existing file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveMode {
    /// Publish only if the destination is still absent.
    CreateNew,
    /// Replacement was authorized in the chooser.
    Replace,
}

/// Which recent-files list a successful pick is remembered in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecentList {
    /// Game executables.
    Game,
    /// Trainer executables.
    Trainer,
    /// Injected DLLs.
    Dll,
}

/// The result of checking a typed path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypedPath {
    /// An open path or an available new save path.
    Ready(PathBuf),
    /// An existing regular file chosen as a save destination.
    ExistingFile(PathBuf),
}

/// The active path awaiting overwrite confirmation, if any.
#[derive(Default)]
pub struct TypedPathDialog {
    awaiting_confirmation: Option<PathBuf>,
}

/// The result of a path check or of the confirmation dialog.
pub enum TypedPathIntent {
    /// The filesystem check succeeded.
    Resolved(TypedPath),
    /// The confirm dialog closed.
    Confirmed(bool),
}

/// The next action for the typed-path UI.
#[derive(Debug, PartialEq, Eq)]
pub enum TypedPathEffect {
    /// Ask before replacing the existing file.
    ConfirmOverwrite,
    /// Close the typed-path dialog and report the accepted path.
    Accept(PathBuf, SaveMode),
}

impl ViewModel for TypedPathDialog {
    type Intent = TypedPathIntent;
    type Effect = TypedPathEffect;

    fn reduce(&mut self, intent: Self::Intent) -> Vec<Self::Effect> {
        match intent {
            TypedPathIntent::Resolved(_) if self.awaiting_confirmation.is_some() => Vec::new(),
            TypedPathIntent::Resolved(TypedPath::Ready(path)) => {
                vec![TypedPathEffect::Accept(path, SaveMode::CreateNew)]
            }
            TypedPathIntent::Resolved(TypedPath::ExistingFile(path)) => {
                self.awaiting_confirmation = Some(path);
                vec![TypedPathEffect::ConfirmOverwrite]
            }
            TypedPathIntent::Confirmed(answer) => self
                .awaiting_confirmation
                .take()
                .filter(|_| answer)
                .map(|path| TypedPathEffect::Accept(path, SaveMode::Replace))
                .into_iter()
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Script;

    #[test]
    fn an_existing_save_path_requires_an_affirmative_answer() {
        let path = PathBuf::from("/exports/profile.toml");
        let existing = || TypedPathIntent::Resolved(TypedPath::ExistingFile(path.clone()));
        let _ = Script::new(TypedPathDialog::default())
            .step(existing(), [TypedPathEffect::ConfirmOverwrite])
            .step(existing(), [])
            .step(TypedPathIntent::Confirmed(false), [])
            .step(TypedPathIntent::Confirmed(true), [])
            .step(existing(), [TypedPathEffect::ConfirmOverwrite])
            .step(
                TypedPathIntent::Confirmed(true),
                [TypedPathEffect::Accept(path, SaveMode::Replace)],
            );
    }

    #[test]
    fn a_new_path_is_accepted_without_replacement() {
        let path = PathBuf::from("/exports/new.toml");
        let _ = Script::new(TypedPathDialog::default()).step(
            TypedPathIntent::Resolved(TypedPath::Ready(path.clone())),
            [TypedPathEffect::Accept(path, SaveMode::CreateNew)],
        );
    }
}
