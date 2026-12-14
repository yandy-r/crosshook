//! Steps and asynchronous outcomes for the Community import wizard.

use crate::launch::preview::{PreviewValidation, Severity};
use crate::profile::editor::{AutoPopulateResult, DiscoveryState, ProfileDraft, ProfileField};
use crate::{ServiceError, ViewModel};

/// Selects discovered values that can fill empty fields in the review draft.
pub fn resolution_edits(
    draft: &ProfileDraft,
    report: &AutoPopulateResult,
) -> Vec<(ProfileField, String)> {
    let steam_prefix = ProfileField::SteamCompatdataPath;
    let runtime_prefix = ProfileField::RuntimePrefixPath;
    // A native profile has no Proton field: the suggestion fills the Steam one,
    // ready for a later switch to Steam.
    let proton = draft
        .runtime
        .proton_field()
        .unwrap_or(ProfileField::SteamProtonPath);
    let missing = |field| draft.text(field).is_some_and(|old| old.trim().is_empty());
    [
        (ProfileField::SteamAppId, &report.app_id),
        (steam_prefix, &report.compatdata_path),
        (runtime_prefix, &report.compatdata_path),
        (proton, &report.proton_path),
    ]
    .into_iter()
    .filter(|(field, value)| {
        value.state == DiscoveryState::Found
            && !value.value.trim().is_empty()
            && missing(*field)
            && (*field != runtime_prefix || missing(steam_prefix))
    })
    .map(|(field, value)| (field, value.value.clone()))
    .collect()
}

/// The five steps of a Community profile import.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Manifest details and the saved profile name.
    #[default]
    Details,
    /// Discover Steam data for paths the manifest leaves blank.
    Resolve,
    /// Edit local paths using the native profile editor.
    Adjust,
    /// Review results from the launch validators.
    Validate,
    /// Review the final profile and save it.
    Summary,
}

impl Step {
    /// Step number, starting at one.
    pub fn number(self) -> u8 {
        match self {
            Self::Details => 1,
            Self::Resolve => 2,
            Self::Adjust => 3,
            Self::Validate => 4,
            Self::Summary => 5,
        }
    }

    /// Heading displayed above the step's controls.
    pub fn title(self) -> &'static str {
        match self {
            Self::Details => "Profile details",
            Self::Resolve => "Auto-resolve",
            Self::Adjust => "Manual adjustment",
            Self::Validate => "Validation",
            Self::Summary => "Summary",
        }
    }
}

/// The host operation owning the wizard while it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Discover missing local values.
    Resolve,
    /// Build and validate the native launch request.
    Validate,
    /// Recheck authorization and save the reviewed profile.
    Save,
    /// Dismiss the wizard.
    Close,
}

/// Discovery report and how many empty fields were filled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    /// Steam discovery outcomes and manual hints.
    pub report: AutoPopulateResult,
    /// Values filled by this scan.
    pub fields_applied: usize,
}

/// A user action or the result of a wizard operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    /// Advance when the host's field checks allow it.
    Next {
        /// Whether required inputs for this step are present.
        ready: bool,
        /// Whether there is an executable path the resolver can inspect.
        can_resolve: bool,
    },
    /// Go back one step.
    Back,
    /// Run auto-resolution again.
    Resolve,
    /// Result of auto-resolution, with the number of fields filled.
    Resolved(Result<Resolution, ServiceError>),
    /// Run validation again.
    Validate,
    /// Result of launch preview and strict validation.
    Validated(Result<PreviewValidation, ServiceError>),
    /// Save the currently reviewed profile.
    Save,
    /// Result of saving the profile.
    Saved(Result<(), ServiceError>),
    /// Close without saving.
    Cancel,
}

/// State of one open wizard. The embedded profile editor owns the draft.
#[derive(Debug, Default)]
pub struct Wizard {
    /// Current step.
    pub step: Step,
    /// Running operation, if any.
    pub busy: Option<Effect>,
    /// Fields discovered by auto-resolution.
    pub resolved_count: usize,
    /// The latest Steam scan shown in auto-resolve.
    pub resolution: Option<AutoPopulateResult>,
    /// Issues for the reviewed draft.
    pub validation: Option<PreviewValidation>,
    /// Last operation failure, shown alongside the controls.
    pub error: Option<ServiceError>,
}

impl Wizard {
    /// Whether the current draft passed validation.
    pub fn can_continue_from_validation(&self) -> bool {
        self.error.is_none()
            && self.validation.as_ref().is_some_and(|validation| {
                validation
                    .issues
                    .iter()
                    .all(|issue| issue.severity != Severity::Fatal)
            })
    }

    fn begin(&mut self, effect: Effect) -> Vec<Effect> {
        self.error = None;
        self.busy = Some(effect);
        vec![effect]
    }
}

impl ViewModel for Wizard {
    type Intent = Intent;
    type Effect = Effect;

    fn reduce(&mut self, intent: Intent) -> Vec<Effect> {
        match intent {
            Intent::Next {
                ready: true,
                can_resolve,
            } if self.busy.is_none() => {
                self.error = None;
                match self.step {
                    Step::Details => {
                        self.step = Step::Resolve;
                        if can_resolve {
                            return self.begin(Effect::Resolve);
                        }
                    }
                    Step::Resolve => self.step = Step::Adjust,
                    Step::Adjust => {
                        self.step = Step::Validate;
                        self.validation = None;
                        return self.begin(Effect::Validate);
                    }
                    Step::Validate if self.can_continue_from_validation() => {
                        self.step = Step::Summary;
                    }
                    Step::Validate | Step::Summary => {}
                }
            }
            Intent::Back if self.busy.is_none() => {
                self.error = None;
                self.step = match self.step {
                    Step::Details | Step::Resolve => Step::Details,
                    Step::Adjust => Step::Resolve,
                    Step::Validate => Step::Adjust,
                    Step::Summary => Step::Validate,
                };
            }
            Intent::Resolve if self.step == Step::Resolve && self.busy.is_none() => {
                return self.begin(Effect::Resolve);
            }
            Intent::Resolved(result) if self.busy == Some(Effect::Resolve) => {
                self.busy = None;
                match result {
                    Ok(result) => {
                        self.resolved_count += result.fields_applied;
                        self.resolution = Some(result.report);
                    }
                    Err(error) => self.error = Some(error),
                }
            }
            Intent::Validate if self.step == Step::Validate && self.busy.is_none() => {
                self.validation = None;
                return self.begin(Effect::Validate);
            }
            Intent::Validated(result) if self.busy == Some(Effect::Validate) => {
                self.busy = None;
                match result {
                    Ok(result) => self.validation = Some(result),
                    Err(error) => self.error = Some(error),
                }
            }
            Intent::Save if self.step == Step::Summary && self.busy.is_none() => {
                return self.begin(Effect::Save);
            }
            Intent::Saved(result) if self.busy == Some(Effect::Save) => {
                self.busy = None;
                match result {
                    Ok(()) => return vec![Effect::Close],
                    Err(error) => self.error = Some(error),
                }
            }
            Intent::Cancel if self.busy != Some(Effect::Save) => return vec![Effect::Close],
            _ => {}
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests;
