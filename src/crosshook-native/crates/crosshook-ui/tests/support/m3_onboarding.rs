//! The onboarding wizard over deterministic data for the M3 pixel snapshots
//! (YAN-3038): the real shell opens its setup wizard on a new "alpha-quest"
//! Proton profile (filled in by the editor runner, so no typing), with a
//! fixed readiness snapshot, and moves to the stage under test. Nothing is
//! read from a store, the host or the clock.

use std::rc::Rc;

use crosshook_ui::bridge::{OnboardingEffects, ProfileEditorEffects, UnavailableChooser};
use crosshook_ui::platform::clipboard::MemoryClipboard;
use crosshook_ui::screens::onboarding::OnboardingHost;
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::onboarding::{OnboardingIntent, OnboardingStage};
use gpui::{
    point, px, AnyWindowHandle, HeadlessAppContext, PlatformInput, ScrollDelta, ScrollEvent,
};

use super::m3_shell;

/// Opens the shell with the setup wizard on `stage`.
pub(super) fn open(
    cx: &mut HeadlessAppContext,
    viewport: (u32, u32),
    stage: OnboardingStage,
) -> anyhow::Result<AnyWindowHandle> {
    let mut host = m3_shell::base_host();
    host.onboarding = Some(onboarding_host());
    let (window, shell) = m3_shell::open(cx, viewport, host, |shell, window, cx| {
        shell.open_wizard(window, cx);
    })?;
    let wizard = cx.update(|cx| shell.read(cx).onboarding().cloned());
    let wizard = wizard.ok_or_else(|| anyhow::anyhow!("the setup wizard was not built"))?;
    cx.update(|cx| {
        wizard.update(cx, |wizard, cx| {
            anyhow::ensure!(wizard.is_open(), "the setup wizard did not open");
            wizard.send(
                OnboardingIntent::GoToStage {
                    stage,
                    method: LaunchMethod::ProtonRun,
                },
                cx,
            );
            Ok(())
        })
    })?;
    m3_shell::settle(cx, window)?;
    if stage == OnboardingStage::Review {
        scroll_body(cx, window, viewport)?;
        m3_shell::settle(cx, window)?;
    }
    Ok(window)
}

/// How far the Review stage's body is wheeled, in logical pixels: past the
/// launch preset and environment variables, so the system checks, host tools
/// and umu-launcher guidance fill the modal at 1280x800; larger viewports
/// clamp to the end.
const REVIEW_SCROLL: f32 = 520.;

/// Wheels the wizard's body (its own scroller, under the modal's center).
fn scroll_body(
    cx: &mut HeadlessAppContext,
    window: AnyWindowHandle,
    (width, _): (u32, u32),
) -> anyhow::Result<()> {
    let wheel = ScrollEvent {
        position: point(px(width as f32 / 2.), px(400.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(-REVIEW_SCROLL))),
        ..Default::default()
    };
    cx.update_window(window, |_, window, cx| {
        window.dispatch_event(PlatformInput::Scroll(wheel), cx);
    })?;
    Ok(())
}

/// The wizard's host: the fixed readiness port and an editor that opens on
/// the filled-in profile.
fn onboarding_host() -> OnboardingHost {
    OnboardingHost {
        runner: Rc::new(OnboardingEffects::new(fakes::Readiness)),
        editor_runner: Rc::new(fakes::FilledNewProfile::new(
            ProfileEditorEffects::creating_runner(fakes::EditorPort, Rc::new(UnavailableChooser)),
        )),
        clipboard: Rc::new(MemoryClipboard::default()),
        links: Rc::new(fakes::NoLinks),
        steam_deck: false,
        first_run: None,
    }
}

/// The fakes behind the wizard's host. Every future resolves at once.
mod fakes {
    use std::future::ready;
    use std::rc::Rc;

    use crosshook_ui::bridge::{
        EffectRunner, LocalFuture, OnboardingPort, ProfileBase, ProfileEditorIntent,
        ProfileEditorModel, ProfileEditorPort, ProfileEditorRuntime, ProfileEditorTestProfile,
    };
    use crosshook_ui::platform::links::{ExternalLinks, LinkOpenError};
    use crosshook_view_model::launch::options::BundledPreset;
    use crosshook_view_model::launch::preview::CsvCoverage;
    use crosshook_view_model::launch::LaunchMethod;
    use crosshook_view_model::onboarding::{
        CheckSeverity, HostToolRow, ReadinessCheck, ReadinessSnapshot, UmuGuidance,
    };
    use crosshook_view_model::profile::editor::{
        empty_profile, ArtKind, AutoPopulateResult, EditorContext, EditorEffect, LoadedProfile,
        ProfileDraft, ProtonInstallOption, ProtonMatchStatus, ProtonSuggestion,
        SteamClientPathInput, SteamMetadataLookupResult, SteamMetadataLookupState,
        TrainerTypeOption, UmuPreference,
    };
    use crosshook_view_model::{ServiceError, ServiceErrorKind};
    use gpui::App;

    const STEAM_ROOT: &str = "/home/gamer/.local/share/Steam";
    const PROTON: &str = "/home/gamer/.local/share/Steam/compatibilitytools.d/GE-Proton10-4";

    /// The readiness port: the same settled snapshot cached and probed.
    pub(super) struct Readiness;

    impl OnboardingPort for Readiness {
        fn cached_snapshot(&self) -> LocalFuture<Result<Option<ReadinessSnapshot>, ServiceError>> {
            Box::pin(ready(Ok(Some(snapshot()))))
        }

        fn check_readiness(&self) -> LocalFuture<Result<ReadinessSnapshot, ServiceError>> {
            Box::pin(ready(Ok(snapshot())))
        }

        fn dismiss_onboarding(&self) -> LocalFuture<Result<(), ServiceError>> {
            Box::pin(ready(Ok(())))
        }

        fn bundled_presets(&self) -> LocalFuture<Result<Vec<BundledPreset>, ServiceError>> {
            Box::pin(ready(Ok(vec![
                preset(
                    "nvidia_performance",
                    "NVIDIA - Performance",
                    "nvidia",
                    "performance",
                ),
                preset("amd_quality", "AMD - Quality", "amd", "quality"),
            ])))
        }
    }

    fn preset(id: &str, name: &str, vendor: &str, mode: &str) -> BundledPreset {
        BundledPreset {
            preset_id: id.to_owned(),
            display_name: name.to_owned(),
            vendor: vendor.to_owned(),
            mode: mode.to_owned(),
            enabled_option_ids: Vec::new(),
        }
    }

    fn check(field: &str, path: &str, message: &str, severity: CheckSeverity) -> ReadinessCheck {
        ReadinessCheck {
            field: field.to_owned(),
            path: path.to_owned(),
            message: message.to_owned(),
            severity,
            remediation: None,
        }
    }

    fn tool(id: &str, name: &str, category: &str, available: bool, required: bool) -> HostToolRow {
        HostToolRow {
            tool_id: id.to_owned(),
            display_name: name.to_owned(),
            category: category.to_owned(),
            is_available: available,
            is_required: required,
            install_distro_family: (!available).then(|| "Arch".to_owned()),
            install_command: (!available).then(|| format!("sudo pacman -S {id}")),
            alternatives: None,
            docs_url: None,
        }
    }

    /// Steam and Proton found, no prefix yet, umu-run missing; a mix of
    /// available and missing host tools; a fixed finish label.
    fn snapshot() -> ReadinessSnapshot {
        let mut prefix = check(
            "game_launched_once",
            "",
            "No Proton game prefix found. Launch a Steam game with Proton at least once to create a prefix.",
            CheckSeverity::Warning,
        );
        prefix.remediation = Some(
            "Enable Proton for a Steam game (Properties > Compatibility) and launch it once."
                .to_owned(),
        );
        ReadinessSnapshot {
            checks: vec![
                check(
                    "steam_installed",
                    STEAM_ROOT,
                    "Steam installation found.",
                    CheckSeverity::Info,
                ),
                check(
                    "proton_available",
                    PROTON,
                    "2 Proton installation(s) found.",
                    CheckSeverity::Info,
                ),
                prefix,
                check(
                    "trainer_available",
                    "",
                    "Trainer availability is verified per-profile when you configure a trainer path.",
                    CheckSeverity::Info,
                ),
                check(
                    "umu_run_available",
                    "",
                    "umu-run not found; CrossHook will use Proton directly. Install umu-launcher for improved runtime bootstrapping.",
                    CheckSeverity::Warning,
                ),
            ],
            tools: vec![
                tool("gamemode", "GameMode", "performance", true, false),
                tool("gamescope", "Gamescope", "performance", false, false),
                tool("mangohud", "MangoHud", "overlay", true, false),
                tool("winetricks", "Winetricks", "prefix_tools", false, true),
            ],
            detected_distro_family: "Arch".to_owned(),
            all_passed: false,
            critical_failures: 0,
            warnings: 2,
            umu_guidance: Some(UmuGuidance {
                install_command: Some("sudo pacman -S umu-launcher".to_owned()),
                docs_url: Some("https://github.com/Open-Wine-Components/umu-launcher".to_owned()),
                description: "Install umu-launcher for better Proton bootstrapping.".to_owned(),
            }),
            deck_caveats: None,
            checked_at: Some("12/08/2026, 10:42 AM".to_owned()),
        }
    }

    /// The new profile the wizard opens on: "alpha-quest", a Proton launch
    /// of Alpha Quest with a FLiNG-style trainer.
    fn filled_profile() -> Box<LoadedProfile<ProfileBase>> {
        let profile: ProfileEditorTestProfile = empty_profile();
        let mut draft = ProfileDraft::from_profile(&profile, "");
        draft.identity.name = "alpha-quest".to_owned();
        draft.identity.game_name = "Alpha Quest".to_owned();
        draft.identity.executable_path = "/home/gamer/Games/Alpha Quest/AlphaQuest.exe".to_owned();
        draft.runtime.launch_method = LaunchMethod::ProtonRun;
        draft.runtime.steam_app_id = "1245620".to_owned();
        draft.runtime.runtime_steam_app_id = "1245620".to_owned();
        draft.runtime.prefix_path = format!("{STEAM_ROOT}/steamapps/compatdata/1245620/pfx");
        draft.runtime.runtime_proton_path = format!("{PROTON}/proton");
        draft.runtime.working_directory = "/home/gamer/Games/Alpha Quest".to_owned();
        draft.trainer.path = "/home/gamer/Trainers/AlphaQuest/trainer.exe".to_owned();
        draft.trainer.trainer_type = "standalone".to_owned();
        Box::new(LoadedProfile {
            name: None,
            base: ProfileBase::new_for_test(profile),
            draft,
        })
    }

    /// The creating runner, except that the new profile it opens is already
    /// filled in.
    pub(super) struct FilledNewProfile(Rc<dyn ProfileEditorRuntime>);

    impl FilledNewProfile {
        pub(super) fn new(inner: Rc<dyn ProfileEditorRuntime>) -> Self {
            Self(inner)
        }
    }

    impl EffectRunner<ProfileEditorModel> for FilledNewProfile {
        fn run(
            &self,
            effect: <ProfileEditorModel as crosshook_view_model::ViewModel>::Effect,
        ) -> LocalFuture<Option<ProfileEditorIntent>> {
            if let EditorEffect::CreateProfile { request } = effect {
                return Box::pin(ready(Some(ProfileEditorIntent::Loaded {
                    request,
                    result: Ok(filled_profile()),
                })));
            }
            self.0.run(effect)
        }
    }

    impl ProfileEditorRuntime for FilledNewProfile {
        fn art_host(&self) -> Option<crosshook_ui::bridge::ProfileEditorArtHost> {
            None
        }
    }

    fn unused() -> ServiceError {
        ServiceError::new(ServiceErrorKind::Internal, "not used by the snapshot")
    }

    /// The editor's port: a fixed context, one Proton install, no lookups.
    pub(super) struct EditorPort;

    impl ProfileEditorPort for EditorPort {
        fn load_context(&self) -> LocalFuture<Result<EditorContext, ServiceError>> {
            Box::pin(ready(Ok(EditorContext {
                configured_steam_client_install_path: String::new(),
                discovered_steam_client_path: STEAM_ROOT.to_owned(),
                has_writable_proton_install_root: true,
                trainer_types: vec![
                    TrainerTypeOption {
                        id: "standalone".to_owned(),
                        display_name: "Standalone / FLiNG-style".to_owned(),
                        requires_network: false,
                    },
                    TrainerTypeOption {
                        id: "unknown".to_owned(),
                        display_name: "Unknown".to_owned(),
                        requires_network: false,
                    },
                ],
                trainer_types_error: None,
                global_umu_preference: UmuPreference::Auto,
                offline_mode: false,
                has_steamgriddb_api_key: false,
                profile_names: vec!["beta-runner".to_owned()],
            })))
        }

        fn load_profile(
            &self,
            _: String,
        ) -> LocalFuture<Result<ProfileEditorTestProfile, ServiceError>> {
            Box::pin(ready(Err(unused())))
        }

        fn list_proton_installs(
            &self,
            _: SteamClientPathInput,
        ) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
            Box::pin(ready(Ok(vec![ProtonInstallOption {
                name: "GE-Proton10-4".to_owned(),
                path: format!("{PROTON}/proton"),
                is_official: false,
            }])))
        }

        fn auto_populate(
            &self,
            _: String,
            _: SteamClientPathInput,
        ) -> LocalFuture<Result<AutoPopulateResult, ServiceError>> {
            Box::pin(ready(Err(unused())))
        }

        fn import_art(&self, _: String, _: ArtKind) -> LocalFuture<Result<String, ServiceError>> {
            Box::pin(ready(Err(unused())))
        }

        fn fetch_art(
            &self,
            _: String,
            _: ArtKind,
        ) -> LocalFuture<Result<Option<String>, ServiceError>> {
            Box::pin(ready(Ok(None)))
        }

        fn save(
            &self,
            _: String,
            _: ProfileEditorTestProfile,
        ) -> LocalFuture<Result<(), ServiceError>> {
            Box::pin(ready(Err(unused())))
        }

        fn check_umu_coverage(&self, _: String) -> LocalFuture<Result<CsvCoverage, ServiceError>> {
            Box::pin(ready(Ok(CsvCoverage::Found)))
        }

        fn fetch_game_metadata(
            &self,
            _: String,
        ) -> LocalFuture<Result<SteamMetadataLookupResult, ServiceError>> {
            Box::pin(ready(Ok(SteamMetadataLookupResult {
                state: SteamMetadataLookupState::Unavailable,
                ..Default::default()
            })))
        }

        fn proton_suggestion(
            &self,
            _: String,
            _: SteamClientPathInput,
        ) -> LocalFuture<Result<ProtonSuggestion, ServiceError>> {
            Box::pin(ready(Ok(ProtonSuggestion {
                status: ProtonMatchStatus::Unknown,
                ..Default::default()
            })))
        }

        fn install_proton_version(&self, _: String) -> LocalFuture<Result<(), ServiceError>> {
            Box::pin(ready(Err(unused())))
        }
    }

    /// Opens nothing (nothing is clicked in a snapshot).
    pub(super) struct NoLinks;

    impl ExternalLinks for NoLinks {
        fn open(&self, _: String, _: &mut App) -> LocalFuture<Result<(), LinkOpenError>> {
            Box::pin(ready(Ok(())))
        }
    }
}
