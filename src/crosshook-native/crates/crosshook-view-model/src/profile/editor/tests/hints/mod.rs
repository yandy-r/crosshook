//! Hints (YAN-2690): the umu coverage note, the game metadata bar and the
//! community runtime suggestion: visibility and exact text, request
//! cadence (never per keystroke, memoized), stale answers and the settled
//! flag `hints_in_flight`.

mod metadata;
mod suggestion;
mod umu;

use super::*;
use crate::launch::preview::CsvCoverage;
use crate::profile::editor::{
    loading_lookup, ProtonMatchStatus, ProtonSuggestion, SteamAppDetails, SteamGenre,
    SteamMetadataLookupResult, SteamMetadataLookupState,
};

/// A context whose global runner is `umu`: profiles without an override
/// get the coverage check.
fn umu_context() -> EditorContext {
    let mut context = context();
    context.global_umu_preference = UmuPreference::Umu;
    context
}

/// A context without a default Steam root, so the effective root is the one
/// derived from the Steam prefix path, or none.
fn derived_root_context() -> EditorContext {
    let mut context = context();
    context.default_steam_client_install_path.clear();
    context
}

/// Mounted with `context`, `target` opening (rid 1); the load answer is
/// the test's to give, since its effects are what the tests assert.
fn opening(context: EditorContext, target: OpenTarget) -> Editor {
    let load = match &target {
        OpenTarget::Existing(name) => Effect::LoadProfile {
            request: rid(1),
            name: name.clone(),
        },
        OpenTarget::New => Effect::CreateProfile { request: rid(1) },
    };
    Script::new(Editor::default())
        .step(Intent::Mount, [Effect::LoadContext])
        .step(Intent::ContextLoaded(Ok(context)), [])
        .step(Intent::Open(target), [load])
        .into_inner()
}

/// The answer to the opening load (rid 1).
fn loaded_as(name: Option<&str>, draft: ProfileDraft) -> Intent {
    Intent::Loaded {
        request: rid(1),
        result: loaded(name, draft),
    }
}

/// Proton installs (rid `request`) listed with nothing.
fn installs_loaded(request: u64) -> Intent {
    Intent::ProtonInstallsLoaded {
        request: rid(request),
        result: Ok(Vec::new()),
    }
}

/// Proton installs requested (rid `request`) under `root`.
fn installs_effect(request: u64, root: Option<&str>) -> Effect {
    Effect::ListProtonInstalls {
        request: rid(request),
        steam_client_install_path: root.map(str::to_owned),
    }
}

/// Install `version` started from the banner (rid `request`).
fn install_effect(request: u64, version: &str) -> Effect {
    Effect::InstallProtonVersion {
        request: rid(request),
        version: version.to_owned(),
    }
}

fn coverage_loaded(request: u64, result: Result<CsvCoverage, ServiceError>) -> Intent {
    Intent::UmuCoverageLoaded {
        request: rid(request),
        result,
    }
}

fn metadata_loaded(
    request: u64,
    result: Result<SteamMetadataLookupResult, ServiceError>,
) -> Intent {
    Intent::GameMetadataLoaded {
        request: rid(request),
        result,
    }
}

fn suggestion_loaded(request: u64, result: Result<ProtonSuggestion, ServiceError>) -> Intent {
    Intent::ProtonSuggestionLoaded {
        request: rid(request),
        result,
    }
}

fn installed(request: u64, result: Result<(), ServiceError>) -> Intent {
    Intent::ProtonVersionInstalled {
        request: rid(request),
        result,
    }
}

/// A `Missing` suggestion: the community requires `version`, which is also
/// the one to install.
fn missing(version: &str) -> ProtonSuggestion {
    ProtonSuggestion {
        status: ProtonMatchStatus::Missing,
        community_version: Some(version.to_owned()),
        matched_install_name: None,
        recommended_version: Some(version.to_owned()),
    }
}

/// A `Matched` suggestion for `version`.
fn matched(version: &str) -> ProtonSuggestion {
    ProtonSuggestion {
        status: ProtonMatchStatus::Matched,
        community_version: Some(version.to_owned()),
        matched_install_name: Some(format!("Proton {version}")),
        recommended_version: None,
    }
}

fn details(name: &str, genres: &[&str]) -> SteamAppDetails {
    SteamAppDetails {
        name: Some(name.to_owned()),
        short_description: None,
        header_image: None,
        genres: genres
            .iter()
            .enumerate()
            .map(|(index, description)| SteamGenre {
                id: format!("{}", index + 1),
                description: (*description).to_owned(),
            })
            .collect(),
    }
}

fn lookup(
    state: SteamMetadataLookupState,
    app_id: &str,
    details: Option<SteamAppDetails>,
) -> SteamMetadataLookupResult {
    SteamMetadataLookupResult {
        app_id: app_id.to_owned(),
        state,
        app_details: details,
        from_cache: matches!(state, SteamMetadataLookupState::Stale),
        is_stale: state == SteamMetadataLookupState::Stale,
    }
}

/// Neutral answers (nothing found) to every list and hint effect of
/// `effects`, in order.
fn neutral(effects: &[Effect]) -> Vec<Intent> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::ListProtonInstalls { request, .. } => Some(Intent::ProtonInstallsLoaded {
                request: *request,
                result: Ok(Vec::new()),
            }),
            Effect::CheckUmuCoverage { request, .. } => {
                Some(coverage_loaded(request.0, Ok(CsvCoverage::Found)))
            }
            Effect::FetchGameMetadata { request, .. } => Some(metadata_loaded(
                request.0,
                Ok(lookup(SteamMetadataLookupState::Ready, "", None)),
            )),
            Effect::LoadProtonSuggestion { request, .. } => {
                Some(suggestion_loaded(request.0, no_suggestion()))
            }
            _ => None,
        })
        .collect()
}
