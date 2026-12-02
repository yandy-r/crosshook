//! `UpdateGameModel` against the Classic `useUpdateGame.ts` /
//! `UpdateGamePanel.tsx` scenarios, with the cancel and detached-start
//! cases made explicit.

use crate::testing::Script;
use crate::ViewModel;
use crate::{ServiceError, ServiceErrorKind};

use super::types::{
    UpdateEffect as E, UpdateIntent as I, UpdateStage as S, UpdateStartError as StartError,
    UpdateValidationOutcome as V,
};
use super::*;

const UPDATER: &str = "/mnt/media/update.exe";
const PROTON: &str = "/proton/proton";
const PREFIX: &str = "/prefixes/god-of-war-ragnarok";
const LOG: &str = "/logs/update-god-of-war-ragnarok.log";
const RUN: &str = "update-1";
const LAUNCHED: &str = "Update executable launched.";

fn set(field: UpdateField, value: &str) -> I {
    I::SetField {
        field,
        value: value.to_owned(),
    }
}

fn error(kind: ServiceErrorKind, message: &str) -> ServiceError {
    ServiceError::new(kind, message)
}

fn source() -> UpdateProfileSource {
    UpdateProfileSource {
        proton_path: PROTON.to_owned(),
        prefix_path: PREFIX.to_owned(),
        steam_app_id: "1599470".to_owned(),
        custom_cover_art_path: " /covers/gow.png ".to_owned(),
    }
}

fn list(names: &[&str], skipped: usize) -> UpdateProfileList {
    UpdateProfileList {
        proton_run_profiles: names.iter().map(|n| (*n).to_owned()).collect(),
        skipped,
    }
}

fn loaded(request: u64, result: Result<UpdateProfileList, ServiceError>) -> I {
    I::ProfilesLoaded { request, result }
}

fn selected(name: &str, request: u64, result: Result<UpdateProfileSource, ServiceError>) -> I {
    I::ProfileLoaded {
        request,
        name: name.to_owned(),
        result,
    }
}

fn started(run_id: &str) -> Result<UpdateResult, UpdateStartError> {
    Ok(UpdateResult {
        succeeded: true,
        message: LAUNCHED.to_owned(),
        helper_log_path: LOG.to_owned(),
        run_id: run_id.to_owned(),
    })
}

fn done(code: Option<i32>, signal: Option<i32>) -> Option<UpdateCompletion> {
    Some(UpdateCompletion { code, signal })
}

fn finished(run_id: &str, completion: Option<UpdateCompletion>) -> I {
    I::Finished {
        run_id: run_id.to_owned(),
        completion,
    }
}

/// A model whose profile list loaded with `a` and `b`.
fn listed() -> UpdateGameModel {
    let mut model = UpdateGameModel::new();
    assert_eq!(model.reduce(I::Mount), vec![E::LoadProfiles { request: 1 }]);
    assert!(model
        .reduce(loaded(1, Ok(list(&["alpha", "beta"], 0))))
        .is_empty());
    model
}

/// `listed()` with `alpha` selected and the updater set: Apply Update may
/// be pressed.
fn ready() -> UpdateGameModel {
    let mut model = listed();
    assert_eq!(
        model.reduce(I::SelectProfile {
            name: "alpha".to_owned(),
        }),
        vec![E::LoadProfile {
            request: 2,
            name: "alpha".to_owned(),
        }]
    );
    assert!(model.reduce(selected("alpha", 2, Ok(source()))).is_empty());
    assert!(model
        .reduce(set(UpdateField::UpdaterPath, UPDATER))
        .is_empty());
    assert!(
        !model.reduce(I::StartPressed).is_empty(),
        "Apply Update may be pressed"
    );
    model
}

/// `ready()`, confirmed and validated (the start is pending).
fn starting() -> UpdateGameModel {
    let mut model = ready();
    assert_eq!(model.reduce(I::StartConfirmed).len(), 1);
    assert_eq!(
        model
            .reduce(I::Validated {
                generation: 1,
                outcome: V::Passed,
            })
            .len(),
        1
    );
    model
}

/// `starting()`, started as [`RUN`].
fn running() -> UpdateGameModel {
    let mut model = starting();
    assert!(model
        .reduce(I::StartFinished {
            generation: 1,
            result: started(RUN),
        })
        .is_empty());
    model
}

fn validate(generation: u64, request: &UpdateGameForm) -> UpdateEffect {
    E::Validate {
        generation,
        request: request.clone(),
    }
}

fn start(generation: u64, request: &UpdateGameForm) -> UpdateEffect {
    E::Start {
        generation,
        request: request.clone(),
    }
}

mod lifecycle;
mod profiles;

#[test]
fn a_new_model_is_idle_with_an_empty_form() {
    let model = UpdateGameModel::new();
    assert_eq!(model.form(), &UpdateGameForm::default());
    assert_eq!(model.stage(), S::Idle);
    assert!(!model.can_start());
    assert!(!model.can_cancel());
    assert!(model.form_editable());
    assert!(model.profiles().is_empty());
    assert!(!model.is_loading_profiles());
    assert_eq!(model.profiles_error(), None);
    assert_eq!(model.profile_placeholder(), "Select a profile");
    assert_eq!(model.selected_profile(), "");
    assert_eq!(model.loading_profile(), None);
    assert_eq!(model.cover_source(), None);
    assert_eq!(model.result(), None);
    assert_eq!(model.helper_log_path(), None);
    assert_eq!(model.run_id(), None);
    assert_eq!(model.error(), None);
    assert!(!model.log_visible());
    assert_eq!(model.status_text(), "");
    assert_eq!(model.hint_text(), "Select a profile and update executable.");
    assert_eq!(model.action_label(), "Apply Update");
    assert_eq!(model.stage_label(), "Idle");
}

#[test]
fn the_confirmation_names_the_profile_and_the_updater() {
    let model = ready();
    assert_eq!(model.confirm_title(), "Apply update to alpha?");
    assert_eq!(
        model.confirm_body(),
        "This will run update.exe inside the Proton prefix. This action cannot be automatically undone."
    );
    let blank = UpdateGameModel::new();
    assert_eq!(blank.confirm_title(), "Apply update to ?");
    assert!(blank
        .confirm_body()
        .starts_with("This will run update executable inside"));
}
