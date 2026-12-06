//! Editor effects through a fake port: chooser cancellation, saving only
//! edited fields, and the YAN-2690 hint effects (their payloads as the
//! view-model asks them, and the core-to-view-model answers the production
//! port converts).

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;

use crosshook_core::protonup::{
    ProtonUpInstallErrorKind, ProtonUpMatchStatus as CoreMatchStatus,
    ProtonUpSuggestion as CoreSuggestion,
};
use crosshook_core::steam_metadata::{
    SteamAppDetails as CoreAppDetails, SteamGenre as CoreGenre,
    SteamMetadataLookupResult as CoreLookup, SteamMetadataLookupState as CoreState,
};
use crosshook_core::umu_database::CsvCoverage as CoreCoverage;
use crosshook_view_model::launch::preview::CsvCoverage;
use crosshook_view_model::profile::editor::{
    AutoPopulateResult, EditorContext, EditorEffect, EditorIntent, OpenTarget, PickerSpec,
    ProfileField, ProtonInstallOption, ProtonMatchStatus, ProtonSuggestion,
    SteamMetadataLookupResult, SteamMetadataLookupState, TrainerTypeOption, UmuPreference,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind, ViewModel};

use super::*;

#[derive(Default)]
struct FakePort {
    imported: RefCell<Vec<(String, ArtKind)>>,
    fetched: RefCell<Vec<(String, ArtKind)>>,
    saved: RefCell<Vec<(String, GameProfile)>>,
    /// Names saved through `create` (a new profile that must not replace one).
    created: RefCell<Vec<String>>,
    /// Every hint lookup, in order: `(operation, argument)`.
    hints: RefCell<Vec<(&'static str, String)>>,
    /// The coverage answer; `Found` (no note) until a test scripts one.
    coverage: RefCell<Option<Result<CsvCoverage, ServiceError>>>,
    /// The metadata answer; absent (an error the view-model hides) until set.
    metadata: RefCell<Option<SteamMetadataLookupResult>>,
    /// The suggestion answer; absent (an error the view-model hides) until set.
    suggestion: RefCell<Option<ProtonSuggestion>>,
    /// The install outcome; a success until a test scripts a failure.
    install: RefCell<Option<Result<(), ServiceError>>>,
}

fn unused<T: 'static>() -> LocalFuture<Result<T, ServiceError>> {
    Box::pin(ready(Err(ServiceError::new(
        ServiceErrorKind::Internal,
        "unused",
    ))))
}

/// A `proton_run` profile with a game name and an app id, so the hints have
/// something to ask about once the context's runner is `umu`.
fn hintable_profile() -> GameProfile {
    let mut profile = empty_profile();
    profile.game.name = "Alpha Quest".to_owned();
    profile.runtime.steam_app_id = "1245620".to_owned();
    profile
}

impl ProfileEditorPort for Rc<FakePort> {
    fn load_context(&self) -> LocalFuture<Result<EditorContext, ServiceError>> {
        unused()
    }
    fn load_profile(&self, _: String) -> LocalFuture<Result<GameProfile, ServiceError>> {
        Box::pin(ready(Ok(hintable_profile())))
    }
    fn list_proton_installs(
        &self,
        _: SteamClientPathInput,
    ) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        unused()
    }
    fn auto_populate(
        &self,
        _: String,
        _: SteamClientPathInput,
    ) -> LocalFuture<Result<AutoPopulateResult, ServiceError>> {
        unused()
    }
    fn import_art(&self, path: String, kind: ArtKind) -> LocalFuture<Result<String, ServiceError>> {
        self.imported.borrow_mut().push((path, kind));
        Box::pin(ready(Ok("/media/imported.png".into())))
    }
    fn fetch_art(
        &self,
        app_id: String,
        kind: ArtKind,
    ) -> LocalFuture<Result<Option<String>, ServiceError>> {
        self.fetched.borrow_mut().push((app_id, kind));
        Box::pin(ready(Ok(Some("/cache/cover.png".into()))))
    }
    fn save(&self, name: String, profile: GameProfile) -> LocalFuture<Result<(), ServiceError>> {
        self.saved.borrow_mut().push((name, profile));
        Box::pin(ready(Ok(())))
    }
    fn create(&self, name: String, _: GameProfile) -> LocalFuture<Result<(), ServiceError>> {
        self.created.borrow_mut().push(name);
        Box::pin(ready(Ok(())))
    }
    fn check_umu_coverage(&self, app_id: String) -> LocalFuture<Result<CsvCoverage, ServiceError>> {
        self.hints.borrow_mut().push(("coverage", app_id));
        Box::pin(ready(
            self.coverage
                .borrow()
                .clone()
                .unwrap_or(Ok(CsvCoverage::Found)),
        ))
    }
    fn fetch_game_metadata(
        &self,
        app_id: String,
    ) -> LocalFuture<Result<SteamMetadataLookupResult, ServiceError>> {
        self.hints.borrow_mut().push(("metadata", app_id));
        Box::pin(ready(
            self.metadata
                .borrow()
                .clone()
                .ok_or_else(|| internal("no metadata scripted")),
        ))
    }
    fn proton_suggestion(
        &self,
        game_name: String,
        steam_client_path: SteamClientPathInput,
    ) -> LocalFuture<Result<ProtonSuggestion, ServiceError>> {
        self.hints.borrow_mut().push((
            "suggestion",
            format!("{game_name}@{}", steam_client_path.configured_default),
        ));
        Box::pin(ready(
            self.suggestion
                .borrow()
                .clone()
                .ok_or_else(|| internal("no suggestion scripted")),
        ))
    }
    fn install_proton_version(&self, version: String) -> LocalFuture<Result<(), ServiceError>> {
        self.hints.borrow_mut().push(("install", version));
        Box::pin(ready(self.install.borrow().clone().unwrap_or(Ok(()))))
    }
}

struct Chooser(Result<Option<String>, ServiceError>);

impl FileChooser for Chooser {
    fn choose(&self, _: PickerSpec) -> LocalFuture<Result<Option<String>, ServiceError>> {
        Box::pin(ready(self.0.clone()))
    }
}

fn internal(message: &str) -> ServiceError {
    ServiceError::new(ServiceErrorKind::Internal, message)
}

fn run(
    port: &Rc<FakePort>,
    chooser: Result<Option<String>, ServiceError>,
    effect: EditorEffect<ProfileBase>,
) -> Option<ProfileEditorIntent> {
    let runner = ProfileEditorEffects::runner(port.clone(), Rc::new(Chooser(chooser)));
    futures_lite_block_on(runner.run(effect))
}

/// Polls a future that resolves without waiting (every fake answers at once).
fn futures_lite_block_on<T>(future: LocalFuture<T>) -> T {
    use std::task::{Context, Poll, Waker};
    let mut future = future;
    let mut cx = Context::from_waker(Waker::noop());
    match future.as_mut().poll(&mut cx) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("fake effects resolve immediately"),
    }
}

/// An editor with a new profile open through the runner's `CreateProfile`.
fn open_new(port: &Rc<FakePort>) -> ProfileEditorModel {
    let mut editor = ProfileEditorModel::default();
    let create = editor.reduce(EditorIntent::Open(OpenTarget::New)).remove(0);
    let loaded = run(port, Ok(None), create).expect("loaded");
    editor.reduce(loaded);
    editor
}

#[test]
fn a_cancelled_chooser_leaves_the_path_unchanged() {
    let port = Rc::new(FakePort::default());
    let mut editor = open_new(&port);
    let field = ProfileField::ExecutablePath;
    editor.reduce(EditorIntent::SetText {
        field,
        value: "/games/current.exe".to_owned(),
    });
    let browse = editor.reduce(EditorIntent::Browse(field)).remove(0);
    let cancelled = run(&port, Ok(None), browse).expect("chooser completion");
    assert!(editor.reduce(cancelled).is_empty());
    assert_eq!(
        editor.draft().identity.executable_path,
        "/games/current.exe"
    );
    assert_eq!(editor.field_error(field), None);
    assert!(port.saved.borrow().is_empty());
}

#[test]
fn art_import_uses_the_portal_result_without_a_second_save_path() {
    let port = Rc::new(FakePort::default());
    let effect = open_new(&port)
        .reduce(EditorIntent::ImportArt(ProfileField::CoverArtPath))
        .remove(0);
    let answer = run(&port, Ok(Some("/home/deck/cover.png".into())), effect);
    assert!(matches!(
        answer,
        Some(EditorIntent::ArtImported {
            field: ProfileField::CoverArtPath,
            result: Ok(Some(path)),
            ..
        }) if path == "/media/imported.png"
    ));
    assert_eq!(
        *port.imported.borrow(),
        [("/home/deck/cover.png".into(), ArtKind::Cover)]
    );
    assert!(port.saved.borrow().is_empty());
}

#[test]
fn art_fetch_uses_the_requested_kind_and_never_saves() {
    let port = Rc::new(FakePort::default());
    let mut editor = open_new(&port);
    editor.reduce(EditorIntent::SetText {
        field: ProfileField::RuntimeSteamAppId,
        value: "440".into(),
    });
    let effect = editor
        .reduce(EditorIntent::FetchArt(ProfileField::BackgroundArtPath))
        .remove(0);
    let answer = run(&port, Ok(None), effect);
    assert!(matches!(
        answer,
        Some(EditorIntent::ArtFetched {
            field: ProfileField::BackgroundArtPath,
            result: Ok(Some(_)),
            ..
        })
    ));
    assert_eq!(
        *port.fetched.borrow(),
        [("440".into(), ArtKind::Background)]
    );
    assert!(port.saved.borrow().is_empty());
}

#[test]
fn save_applies_only_the_edited_fields_to_the_new_profile() {
    let port = Rc::new(FakePort::default());
    let mut editor = open_new(&port);
    for (field, value) in [
        (ProfileField::ProfileName, "Alpha"),
        (ProfileField::GameName, "Edited"),
        (ProfileField::ExecutablePath, "/g/a.exe"),
    ] {
        editor.reduce(EditorIntent::SetText {
            field,
            value: value.to_owned(),
        });
    }
    let save = editor.reduce(EditorIntent::Save).remove(0);
    let answer = run(&port, Ok(None), save);
    assert!(matches!(
        answer,
        Some(EditorIntent::SaveFinished { result: Ok(()), .. })
    ));
    let saved = port.saved.borrow();
    let (name, profile) = &saved[0];
    assert_eq!(name, "Alpha");
    let mut expected = empty_profile();
    expected.game.name = "Edited".to_owned();
    expected.game.executable_path = "/g/a.exe".to_owned();
    expected.runtime.working_directory = "/g".to_owned();
    assert_eq!(profile, &expected);
}

/// A new profile ready to save as `name`, and the save effect the editor emits for it.
fn new_profile_save(port: &Rc<FakePort>, name: &str) -> EditorEffect<ProfileBase> {
    let mut editor = open_new(port);
    for (field, value) in [
        (ProfileField::ProfileName, name),
        (ProfileField::GameName, "Game"),
        (ProfileField::ExecutablePath, "/g/a.exe"),
    ] {
        editor.reduce(EditorIntent::SetText {
            field,
            value: value.to_owned(),
        });
    }
    editor.reduce(EditorIntent::Save).remove(0)
}

#[test]
fn a_creating_runner_saves_a_new_profile_through_create_and_an_ordinary_runner_does_not() {
    let port = Rc::new(FakePort::default());
    let save = new_profile_save(&port, "Alpha");

    let creating = ProfileEditorEffects::creating_runner(port.clone(), Rc::new(Chooser(Ok(None))));
    let answer = futures_lite_block_on(creating.run(save.clone()));
    assert!(matches!(
        answer,
        Some(EditorIntent::SaveFinished { result: Ok(()), .. })
    ));
    assert_eq!(*port.created.borrow(), ["Alpha"]);
    assert!(port.saved.borrow().is_empty(), "no plain save was made");

    run(&port, Ok(None), save);
    assert_eq!(
        port.saved
            .borrow()
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["Alpha"],
        "the Profiles screen's runner still upserts (its overwrite review decides)"
    );
    assert_eq!(port.created.borrow().len(), 1);
}

#[test]
fn a_creating_runner_still_saves_an_opened_profile_with_save() {
    let port = Rc::new(FakePort::default());
    let mut editor = ProfileEditorModel::default();
    let load = editor
        .reduce(EditorIntent::Open(OpenTarget::Existing("Alpha".to_owned())))
        .remove(0);
    let creating = ProfileEditorEffects::creating_runner(port.clone(), Rc::new(Chooser(Ok(None))));
    let loaded = futures_lite_block_on(creating.run(load)).expect("loaded");
    editor.reduce(loaded);
    for (field, value) in [
        (ProfileField::GameName, "Edited"),
        (ProfileField::ExecutablePath, "/g/a.exe"),
    ] {
        editor.reduce(EditorIntent::SetText {
            field,
            value: value.to_owned(),
        });
    }
    let save = editor.reduce(EditorIntent::Save).remove(0);
    futures_lite_block_on(creating.run(save));
    assert!(port.created.borrow().is_empty());
    assert_eq!(port.saved.borrow().len(), 1);
}

/// An editor whose context has the `umu` global runner and the `/steam`
/// root, with the hintable profile open as `Alpha`: the load asks every
/// hint at once. Returns the editor and the effects the load produced.
fn opened_with_hints(port: &Rc<FakePort>) -> (ProfileEditorModel, Vec<EditorEffect<ProfileBase>>) {
    let mut editor = ProfileEditorModel::default();
    assert_eq!(
        editor.reduce(EditorIntent::Mount),
        [EditorEffect::LoadContext]
    );
    let context = EditorContext {
        configured_steam_client_install_path: "/steam".to_owned(),
        discovered_steam_client_path: "/steam-default".to_owned(),
        has_writable_proton_install_root: true,
        trainer_types: Vec::<TrainerTypeOption>::new(),
        trainer_types_error: None,
        global_umu_preference: UmuPreference::Umu,
        offline_mode: false,
        has_steamgriddb_api_key: true,
        profile_names: Vec::new(),
    };
    // No profile yet: the context loads with nothing to ask.
    assert!(editor
        .reduce(EditorIntent::ContextLoaded(Ok(context)))
        .is_empty());
    let load = only(editor.reduce(EditorIntent::Open(OpenTarget::Existing("Alpha".to_owned()))));
    let EditorEffect::LoadProfile { .. } = load else {
        panic!("the open loads the profile");
    };
    let loaded = run(port, Ok(None), load).expect("loaded");
    let effects = editor.reduce(loaded);
    (editor, effects)
}

/// The only element of `effects`.
fn only<T: std::fmt::Debug>(effects: Vec<T>) -> T {
    assert_eq!(effects.len(), 1, "exactly one effect: {effects:?}");
    effects.into_iter().next().expect("one effect")
}

/// The one effect of `kind` among `effects`.
fn one(
    effects: &[EditorEffect<ProfileBase>],
    kind: fn(&EditorEffect<ProfileBase>) -> bool,
) -> &EditorEffect<ProfileBase> {
    let matches: Vec<_> = effects.iter().filter(|effect| kind(effect)).collect();
    assert_eq!(matches.len(), 1, "one effect of that kind: {effects:?}");
    matches[0]
}

/// A `Missing` suggestion for `version`, which is also the one to install.
fn missing(version: &str) -> ProtonSuggestion {
    ProtonSuggestion {
        status: ProtonMatchStatus::Missing,
        community_version: Some(version.to_owned()),
        matched_install_name: None,
        recommended_version: Some(version.to_owned()),
    }
}

#[test]
fn hint_effects_carry_the_view_models_payloads_and_echo_their_request_ids() {
    let port = Rc::new(FakePort::default());
    *port.coverage.borrow_mut() = Some(Ok(CsvCoverage::Missing));
    *port.metadata.borrow_mut() = Some(SteamMetadataLookupResult {
        app_id: String::new(),
        state: SteamMetadataLookupState::Stale,
        app_details: None,
        from_cache: true,
        is_stale: true,
    });
    *port.suggestion.borrow_mut() = Some(ProtonSuggestion::default());
    *port.install.borrow_mut() = Some(Ok(()));
    let (mut editor, effects) = opened_with_hints(&port);

    // The load asked the coverage of the umu app id, the metadata of the app
    // id and the suggestion for the game under the context's Steam root.
    let coverage = one(&effects, |e| {
        matches!(e, EditorEffect::CheckUmuCoverage { .. })
    });
    let coverage_request = match coverage {
        EditorEffect::CheckUmuCoverage { request, app_id } => {
            assert_eq!(app_id, "1245620");
            *request
        }
        _ => unreachable!(),
    };
    let metadata = one(&effects, |e| {
        matches!(e, EditorEffect::FetchGameMetadata { .. })
    });
    let metadata_request = match metadata {
        EditorEffect::FetchGameMetadata { request, app_id } => {
            assert_eq!(app_id, "1245620");
            *request
        }
        _ => unreachable!(),
    };
    let suggestion = one(&effects, |e| {
        matches!(e, EditorEffect::LoadProtonSuggestion { .. })
    });
    let suggestion_request = match suggestion {
        EditorEffect::LoadProtonSuggestion {
            request,
            game_name,
            steam_client_path,
        } => {
            assert_eq!(game_name, "Alpha Quest");
            assert_eq!(steam_client_path.configured_default, "/steam");
            *request
        }
        _ => unreachable!(),
    };

    // Each answer echoes its request id and carries the port's result.
    assert!(matches!(
        run(&port, Ok(None), coverage.clone()),
        Some(EditorIntent::UmuCoverageLoaded {
            request,
            result: Ok(CsvCoverage::Missing)
        }) if request == coverage_request
    ));
    assert!(matches!(
        run(&port, Ok(None), metadata.clone()),
        Some(EditorIntent::GameMetadataLoaded {
            request,
            result: Ok(SteamMetadataLookupResult {
                state: SteamMetadataLookupState::Stale,
                ..
            })
        }) if request == metadata_request
    ));
    assert!(matches!(
        run(&port, Ok(None), suggestion.clone()),
        Some(EditorIntent::ProtonSuggestionLoaded {
            request,
            result: Ok(_)
        }) if request == suggestion_request
    ));
    assert_eq!(
        *port.hints.borrow(),
        [
            ("coverage", "1245620".to_owned()),
            ("metadata", "1245620".to_owned()),
            ("suggestion", "Alpha Quest@/steam".to_owned()),
        ]
    );

    // A `Missing` suggestion answered for its request shows the banner; its
    // Install then asks for the recommended version, and the answer echoes
    // the install's request.
    assert!(editor
        .reduce(EditorIntent::ProtonSuggestionLoaded {
            request: suggestion_request,
            result: Ok(missing("GE-Proton9-27")),
        })
        .is_empty());
    assert!(editor.runtime_suggestion_banner().is_some());
    let install = only(editor.reduce(EditorIntent::InstallSuggestedProton));
    let install_request = match &install {
        EditorEffect::InstallProtonVersion { request, version } => {
            assert_eq!(version, "GE-Proton9-27");
            *request
        }
        _ => unreachable!(),
    };
    assert!(matches!(
        run(&port, Ok(None), install),
        Some(EditorIntent::ProtonVersionInstalled {
            request,
            result: Ok(())
        }) if request == install_request
    ));
    assert_eq!(
        port.hints.borrow().last(),
        Some(&("install", "GE-Proton9-27".to_owned()))
    );
    assert!(port.saved.borrow().is_empty(), "hints never save");
}

#[test]
fn a_suggestion_lookup_failure_is_an_error_the_view_model_hides() {
    let port = Rc::new(FakePort::default());
    let (mut editor, effects) = opened_with_hints(&port);
    let suggestion = one(&effects, |e| {
        matches!(e, EditorEffect::LoadProtonSuggestion { .. })
    })
    .clone();
    let EditorEffect::LoadProtonSuggestion { request, .. } = suggestion else {
        unreachable!()
    };
    // Nothing scripted: the error goes back as `Err`, never as a suggestion.
    let answer = run(&port, Ok(None), suggestion).expect("every effect answers");
    assert!(matches!(
        &answer,
        EditorIntent::ProtonSuggestionLoaded {
            request: answered,
            result: Err(error),
        } if *answered == request && error.message == "no suggestion scripted"
    ));
    assert!(editor.reduce(answer).is_empty());
    assert!(editor.runtime_suggestion_banner().is_none());
}

#[test]
fn an_install_failure_is_the_error_its_banner_shows() {
    let port = Rc::new(FakePort::default());
    *port.suggestion.borrow_mut() = Some(missing("GE-Proton9-27"));
    *port.install.borrow_mut() = Some(Err(ServiceError::new(
        ServiceErrorKind::Unavailable,
        "offline mode is enabled",
    )));
    let (mut editor, effects) = opened_with_hints(&port);
    let request = match one(&effects, |e| {
        matches!(e, EditorEffect::LoadProtonSuggestion { .. })
    }) {
        EditorEffect::LoadProtonSuggestion { request, .. } => *request,
        _ => unreachable!(),
    };
    assert!(editor
        .reduce(EditorIntent::ProtonSuggestionLoaded {
            request,
            result: Ok(missing("GE-Proton9-27")),
        })
        .is_empty());
    let install = only(editor.reduce(EditorIntent::InstallSuggestedProton));
    let answer = run(&port, Ok(None), install).expect("every effect answers");
    // Reduced, the failure stays in the banner, with its message.
    assert!(editor.reduce(answer).is_empty());
    let banner = editor
        .runtime_suggestion_banner()
        .expect("the banner stays");
    assert_eq!(banner.error, Some("offline mode is enabled"));
    assert_eq!(
        banner.install_label,
        crosshook_view_model::profile::editor::RUNTIME_SUGGESTION_INSTALL
    );
    assert!(banner.can_install);
}

/// What the production port hands the view for each core answer: the
/// view-model's own conversions, exercised the way `extras.rs` uses them.
#[test]
fn core_hint_answers_convert_to_the_view_model_shapes_the_view_renders() {
    // Coverage, all three answers.
    for (core, expected) in [
        (CoreCoverage::Found, CsvCoverage::Found),
        (CoreCoverage::Missing, CsvCoverage::Missing),
        (CoreCoverage::Unknown, CsvCoverage::Unknown),
    ] {
        let converted: CsvCoverage = core.into();
        assert_eq!(converted, expected);
    }

    // A stale lookup keeps its details and the view-model's `Stale` state
    // (the bar shows them with the `Cached` chip).
    let stale: SteamMetadataLookupResult = CoreLookup {
        app_id: "1245620".to_owned(),
        state: CoreState::Stale,
        app_details: Some(CoreAppDetails {
            name: Some("Elden Ring".to_owned()),
            short_description: None,
            header_image: None,
            genres: vec![CoreGenre {
                id: "1".to_owned(),
                description: "Action".to_owned(),
            }],
        }),
        from_cache: true,
        is_stale: true,
    }
    .into();
    assert_eq!(stale.state, SteamMetadataLookupState::Stale);
    assert_eq!(
        stale.app_details.as_ref().and_then(|d| d.name.as_deref()),
        Some("Elden Ring")
    );
    assert_eq!(stale.app_details.as_ref().map(|d| d.genres.len()), Some(1));
    assert!(stale.from_cache && stale.is_stale);
    for (core, expected) in [
        (CoreState::Idle, SteamMetadataLookupState::Idle),
        (CoreState::Ready, SteamMetadataLookupState::Ready),
        (
            CoreState::Unavailable,
            SteamMetadataLookupState::Unavailable,
        ),
    ] {
        let converted: SteamMetadataLookupState = core.into();
        assert_eq!(converted, expected);
    }

    // A `Missing` suggestion keeps its version fields, in the view-model's
    // shape (the banner names the version and the install button enables).
    let missing: ProtonSuggestion = CoreSuggestion {
        status: CoreMatchStatus::Missing,
        community_version: Some("GE-Proton9-27".to_owned()),
        matched_install_name: None,
        recommended_version: Some("GE-Proton9-27".to_owned()),
    }
    .into();
    assert_eq!(missing.status, ProtonMatchStatus::Missing);
    assert_eq!(missing.community_version.as_deref(), Some("GE-Proton9-27"));
    assert_eq!(
        missing.recommended_version.as_deref(),
        Some("GE-Proton9-27")
    );
    assert_eq!(missing.installable_version(), Some("GE-Proton9-27"));
    let matched: ProtonSuggestion = CoreSuggestion {
        status: CoreMatchStatus::Matched,
        community_version: Some("GE-Proton9-27".to_owned()),
        matched_install_name: Some("Proton 9.0 (Steam)".to_owned()),
        recommended_version: None,
    }
    .into();
    assert_eq!(matched.status, ProtonMatchStatus::Matched);
    assert_eq!(
        ProtonMatchStatus::from(CoreMatchStatus::Unknown),
        ProtonMatchStatus::Unknown
    );
}

/// The install result mapping the production port applies (Classic's
/// `error_message ?? error_kind ?? 'Install failed'`), through the pure
/// helper the port uses.
#[test]
fn a_failed_install_result_is_the_banners_error() {
    use super::extras::install_outcome;
    let failed = crosshook_core::protonup::ProtonUpInstallResult {
        success: false,
        installed_path: None,
        error_kind: Some(ProtonUpInstallErrorKind::NetworkError),
        error_message: Some("offline mode is enabled".to_owned()),
    };
    assert_eq!(
        install_outcome(failed).expect_err("failed"),
        ServiceError::new(ServiceErrorKind::Unavailable, "offline mode is enabled")
    );
    assert_eq!(
        install_outcome(crosshook_core::protonup::ProtonUpInstallResult {
            success: true,
            installed_path: Some("/steam/compatibilitytools.d/GE-Proton9-27".to_owned()),
            error_kind: None,
            error_message: None,
        }),
        Ok(())
    );
}
