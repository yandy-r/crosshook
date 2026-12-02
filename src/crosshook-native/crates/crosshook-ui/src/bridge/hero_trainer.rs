//! Hero Trainer tab service calls: loading the trainer draft and saving
//! it through `ProfileWriter` with the autosave revision check.
//!
//! Revisions identify a profile *as `ProfileWriter::save` would write
//! it* (draft applied, `normalize_profile`, unknown keys cleared), hashed
//! exactly as [`super::profile_autosave`] does. Each write also passes its
//! save request id as a runtime-only write origin, so the M2-12 machine
//! recognises its own normalized `profiles-changed` echo in either delivery
//! order. Every write re-reads the
//! file first and refuses a changed file instead of overwriting an
//! outside edit; "Keep my changes" replays only the trainer fields the
//! user edited onto the newer file.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::WriteOrigin;
use crosshook_core::profile::{normalize_profile, GameProfile};
use crosshook_view_model::hero::{HeroProfile, TrainerDraft};
use crosshook_view_model::profile::autosave::RevisionHash;
use crosshook_view_model::profile::editor::TrainerTypeOption;
use crosshook_view_model::ServiceError;

use super::call::LocalFuture;
use super::profile_editor::{load_for_edit, ProfileBase};
use super::session::run_on;
use super::Session;

/// A loaded trainer draft and the base it was read from.
#[derive(Debug, Clone)]
pub struct TrainerLoad {
    /// The backend profile the draft was read from.
    pub base: ProfileBase,
    /// The editable trainer and injection values.
    pub draft: TrainerDraft,
    /// Revision of the file as loaded.
    pub revision: RevisionHash,
}

/// One trainer autosave write.
#[derive(Debug, Clone)]
pub struct TrainerSaveJob {
    /// Runtime-only correlation token derived from the save request id.
    pub origin: WriteOrigin,
    /// Saved profile name (trimmed).
    pub name: String,
    /// The base the draft was edited from.
    pub base: ProfileBase,
    /// The draft snapshot to write.
    pub draft: TrainerDraft,
    /// The revision the file must still have; `None` skips the check.
    pub expected: Option<RevisionHash>,
    /// Replay only the edited trainer fields onto the file as it is now.
    pub keep_mine: bool,
}

/// What a trainer write did.
#[derive(Debug)]
pub enum TrainerSaveOutcome {
    /// Written; the profile as re-read and its revision.
    Committed {
        /// Re-read draft and base.
        loaded: Box<TrainerLoad>,
        /// Its revision.
        revision: RevisionHash,
    },
    /// Nothing written: the file changed since the machine last saw it.
    ChangedOnDisk {
        /// The file's revision now.
        revision: RevisionHash,
    },
    /// Nothing written, or the write failed.
    Failed(ServiceError),
}

/// The service calls the Trainer tab needs.
pub trait TrainerPort: 'static {
    /// The trainer draft of profile `name`, as the editor loads it.
    fn load(&self, name: String) -> LocalFuture<Result<TrainerLoad, ServiceError>>;
    /// Writes `job` through `ProfileWriter::save_with_origin`.
    fn save(&self, job: TrainerSaveJob) -> LocalFuture<TrainerSaveOutcome>;
    /// The trainer type catalog for the type select.
    fn trainer_types(&self) -> LocalFuture<Result<Vec<TrainerTypeOption>, ServiceError>>;
}

/// The revision of `draft` applied to `base`, as the writer would store it.
#[must_use]
pub fn trainer_draft_revision(base: &ProfileBase, draft: &TrainerDraft) -> RevisionHash {
    revision_of(apply_trainer_draft(&base.0, draft))
}

/// The revision of a profile loaded for editing, unedited.
#[must_use]
pub fn trainer_loaded_revision(base: &ProfileBase) -> RevisionHash {
    revision_of(base.0.clone())
}

fn revision_of(profile: GameProfile) -> RevisionHash {
    let mut profile = normalize_profile(profile);
    profile.clear_extra();
    let mut hasher = DefaultHasher::new();
    format!("{profile:?}").hash(&mut hasher);
    RevisionHash::new(format!("{:016x}", hasher.finish()))
}

/// The trainer draft of a backend profile, as the hero summary reads it.
#[must_use]
pub fn trainer_draft_of(profile: &GameProfile) -> TrainerDraft {
    HeroProfile::from_profile(profile).trainer_draft()
}

/// `base` with every trainer field of `draft` written onto it. Unknown
/// keys and every other section stay as `base` holds them; hook extras
/// are kept by hook id.
#[must_use]
pub fn apply_trainer_draft(base: &GameProfile, draft: &TrainerDraft) -> GameProfile {
    let mut profile = base.clone();
    write_trainer(&mut profile, draft);
    profile
}

/// `target` with only the trainer fields `draft` changed against `base`
/// written onto it ("Keep my changes" over a newer file).
#[must_use]
pub fn apply_trainer_draft_onto(
    target: &GameProfile,
    base: &GameProfile,
    draft: &TrainerDraft,
) -> GameProfile {
    let mut profile = target.clone();
    let original = trainer_draft_of(base);
    apply_changed(&mut profile, target, &original, draft);
    profile
}

fn write_trainer(profile: &mut GameProfile, draft: &TrainerDraft) {
    profile.trainer.path.clone_from(&draft.trainer_path);
    profile.trainer.trainer_type.clone_from(&draft.trainer_type);
    profile.trainer.loading_mode = core_loading_mode(draft.loading_mode);
    // Only an actual change materializes a trainer-owned gamescope copy;
    // an untouched inherited (game-derived) config stays inherited.
    let inherited = profile.launch.resolved_trainer_gamescope();
    if draft.gamescope_enabled != inherited.enabled {
        let mut gamescope = inherited;
        gamescope.enabled = draft.gamescope_enabled;
        profile.launch.trainer_gamescope = gamescope;
    }
    write_injection(profile, draft);
}

fn apply_changed(
    profile: &mut GameProfile,
    target: &GameProfile,
    original: &TrainerDraft,
    draft: &TrainerDraft,
) {
    if draft.trainer_path != original.trainer_path {
        profile.trainer.path.clone_from(&draft.trainer_path);
    }
    if draft.trainer_type != original.trainer_type {
        profile.trainer.trainer_type.clone_from(&draft.trainer_type);
    }
    if draft.loading_mode != original.loading_mode {
        profile.trainer.loading_mode = core_loading_mode(draft.loading_mode);
    }
    if draft.gamescope_enabled != original.gamescope_enabled {
        let mut gamescope = target.launch.resolved_trainer_gamescope();
        gamescope.enabled = draft.gamescope_enabled;
        profile.launch.trainer_gamescope = gamescope;
    }
    // Injection merges field by field: only locally changed fields
    // overwrite the target, so an outside edit to an unedited field (a
    // method, a hook) survives "Keep my changes".
    let (before, after) = (&original.injection, &draft.injection);
    if after.loaded_hooks != before.loaded_hooks {
        write_hooks(profile, &after.loaded_hooks);
    }
    if after.method != before.method {
        profile.injection.method = core_method(after.method);
    }
    if after.stage != before.stage {
        profile.injection.stage = core_stage(after.stage);
    }
    if after.timeout_ms != before.timeout_ms {
        profile.injection.timeout_ms = after.timeout_ms;
    }
    if after.fallback != before.fallback {
        profile.injection.fallback = core_fallback(after.fallback);
    }
    if after != before {
        refresh_mirrors(profile);
    }
}

fn core_method(
    method: crosshook_view_model::hero::InjectionMethod,
) -> crosshook_core::profile::InjectionMethod {
    use crosshook_core::profile::InjectionMethod as Core;
    use crosshook_view_model::hero::InjectionMethod as View;
    match method {
        View::Disabled => Core::Disabled,
        View::LoadLibrary => Core::LoadLibrary,
        View::ManualMap => Core::ManualMap,
    }
}

fn core_stage(
    stage: crosshook_view_model::hero::InjectionStage,
) -> crosshook_core::profile::InjectionStage {
    use crosshook_core::profile::InjectionStage as Core;
    use crosshook_view_model::hero::InjectionStage as View;
    match stage {
        View::TrainerLaunch => Core::TrainerLaunch,
        View::GameProcessReady => Core::GameProcessReady,
        View::Manual => Core::Manual,
    }
}

fn core_fallback(
    fallback: crosshook_view_model::hero::InjectionFallback,
) -> crosshook_core::profile::InjectionFallback {
    use crosshook_core::profile::InjectionFallback as Core;
    use crosshook_view_model::hero::InjectionFallback as View;
    match fallback {
        View::WarnAndContinue => Core::WarnAndContinue,
        View::DisableHook => Core::DisableHook,
        View::AbortLaunch => Core::AbortLaunch,
    }
}

/// Writes `hooks` as the profile's canonical hooks, keeping each kept
/// hook's unknown TOML keys by id, and refreshes the legacy mirrors.
fn write_hooks(profile: &mut GameProfile, hooks: &[crosshook_view_model::hero::LoadedDllHook]) {
    let extras: std::collections::HashMap<String, _> = profile
        .injection
        .loaded_hooks
        .iter()
        .map(|hook| (hook.id.clone(), hook.extra.clone()))
        .collect();
    profile.injection.loaded_hooks = hooks
        .iter()
        .map(|hook| crosshook_core::profile::LoadedDllHook {
            id: hook.id.clone(),
            name: hook.name.clone(),
            path: hook.path.clone(),
            enabled: hook.enabled,
            extra: extras.get(&hook.id).cloned().unwrap_or_default(),
        })
        .collect();
    refresh_mirrors(profile);
}

/// Refreshes `dll_paths`/`inject_on_launch` from the canonical hooks.
fn refresh_mirrors(profile: &mut GameProfile) {
    profile.injection.dll_paths = profile
        .injection
        .loaded_hooks
        .iter()
        .map(|hook| hook.path.clone())
        .collect();
    profile.injection.inject_on_launch = profile
        .injection
        .loaded_hooks
        .iter()
        .map(|hook| hook.enabled)
        .collect();
}

fn write_injection(profile: &mut GameProfile, draft: &TrainerDraft) {
    write_hooks(profile, &draft.injection.loaded_hooks);
    profile.injection.method = core_method(draft.injection.method);
    profile.injection.stage = core_stage(draft.injection.stage);
    profile.injection.timeout_ms = draft.injection.timeout_ms;
    profile.injection.fallback = core_fallback(draft.injection.fallback);
    refresh_mirrors(profile);
}

fn core_loading_mode(
    mode: crosshook_view_model::profile::editor::TrainerLoadingMode,
) -> crosshook_core::profile::TrainerLoadingMode {
    use crosshook_core::profile::TrainerLoadingMode as Core;
    use crosshook_view_model::profile::editor::TrainerLoadingMode as View;
    match mode {
        View::SourceDirectory => Core::SourceDirectory,
        View::CopyToPrefix => Core::CopyToPrefix,
    }
}

/// A trainer load holding `draft` on an otherwise-default profile, for
/// UI tests whose fake port has no store. The base is the draft applied
/// to a default profile, so its revision matches the draft's.
#[must_use]
pub fn trainer_test_load(draft: TrainerDraft) -> TrainerLoad {
    let profile = apply_trainer_draft(&GameProfile::default(), &draft);
    let base = ProfileBase(profile);
    let revision = trainer_loaded_revision(&base);
    TrainerLoad {
        base,
        draft,
        revision,
    }
}

/// The production trainer port over `crosshook-app`.
#[derive(Clone)]
pub struct AppTrainer {
    app: BootstrappedApp,
}

impl AppTrainer {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
        }
    }

    /// A port over a test fixture's app.
    #[cfg(feature = "test-support")]
    pub fn for_fixture(fixture: &super::fixture::FixtureApp) -> Self {
        Self {
            app: fixture.app().clone(),
        }
    }
}

async fn write(app: BootstrappedApp, job: TrainerSaveJob) -> TrainerSaveOutcome {
    let TrainerSaveJob {
        origin,
        name,
        base,
        draft,
        expected,
        keep_mine,
    } = job;
    let disk = match load_for_edit(&app, name.clone()).await {
        Ok(disk) => Some(disk),
        Err(error) => {
            let error = ServiceError::from(error);
            if !(keep_mine && error.kind == crosshook_view_model::ServiceErrorKind::NotFound) {
                return TrainerSaveOutcome::Failed(error);
            }
            None
        }
    };
    let profile = if keep_mine {
        match &disk {
            Some(disk) => apply_trainer_draft_onto(disk, &base.0, &draft),
            None => apply_trainer_draft(&base.0, &draft),
        }
    } else if let Some(disk) = disk {
        let current = revision_of(disk);
        if expected
            .as_ref()
            .is_some_and(|expected| *expected != current)
        {
            return TrainerSaveOutcome::ChangedOnDisk { revision: current };
        }
        apply_trainer_draft(&base.0, &draft)
    } else {
        unreachable!("a failed read returned above unless keeping local changes")
    };
    // Keep the exact profile handed to the writer: when the re-read
    // fails, the fallback must adopt what was written (a keep-mine merge
    // can differ from the old base), not the stale base.
    let written_profile = profile.clone();
    if let Err(error) = app
        .services()
        .profiles
        .save_with_origin(name.clone(), profile, origin)
        .await
    {
        return TrainerSaveOutcome::Failed(error.into());
    }
    match load_for_edit(&app, name.clone()).await {
        Ok(written) => {
            let revision = revision_of(written.clone());
            TrainerSaveOutcome::Committed {
                loaded: Box::new(TrainerLoad {
                    draft: trainer_draft_of(&written),
                    base: ProfileBase(written),
                    revision: revision.clone(),
                }),
                revision,
            }
        }
        Err(error) => {
            tracing::warn!(%error, "profile re-read after trainer autosave failed");
            let revision = revision_of(written_profile.clone());
            TrainerSaveOutcome::Committed {
                loaded: Box::new(TrainerLoad {
                    draft: trainer_draft_of(&written_profile),
                    base: ProfileBase(written_profile),
                    revision: revision.clone(),
                }),
                revision,
            }
        }
    }
}

impl TrainerPort for AppTrainer {
    fn load(&self, name: String) -> LocalFuture<Result<TrainerLoad, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            let profile = load_for_edit(&app, name).await?;
            Ok::<_, crosshook_app::AppError>(profile)
        });
        Box::pin(async move {
            let profile = work.await??;
            let base = ProfileBase(profile);
            let revision = trainer_loaded_revision(&base);
            let draft = trainer_draft_of(&base.0);
            Ok(TrainerLoad {
                base,
                draft,
                revision,
            })
        })
    }

    fn save(&self, job: TrainerSaveJob) -> LocalFuture<TrainerSaveOutcome> {
        let work = run_on(&self.app, write(self.app.clone(), job));
        Box::pin(async move {
            work.await
                .unwrap_or_else(|error: ServiceError| TrainerSaveOutcome::Failed(error))
        })
    }

    fn trainer_types(&self) -> LocalFuture<Result<Vec<TrainerTypeOption>, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            Ok::<_, crosshook_app::AppError>(
                app.services()
                    .offline
                    .trainer_type_catalog()
                    .iter()
                    .map(Into::into)
                    .collect::<Vec<TrainerTypeOption>>(),
            )
        });
        Box::pin(async move { Ok(work.await??) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosshook_view_model::hero::{InjectionConfig, LoadedDllHook};

    fn profile() -> GameProfile {
        let mut profile = GameProfile::default();
        profile.trainer.path = "/old.exe".into();
        profile.injection.loaded_hooks = vec![crosshook_core::profile::LoadedDllHook {
            id: "a".into(),
            name: "A".into(),
            path: "/a.dll".into(),
            enabled: true,
            extra: Default::default(),
        }];
        profile
    }

    #[test]
    fn apply_writes_trainer_and_refreshes_mirrors() {
        let base = profile();
        let mut draft = trainer_draft_of(&base);
        draft.trainer_path = "/new.exe".into();
        draft.injection.loaded_hooks.push(LoadedDllHook {
            id: "b".into(),
            name: "B".into(),
            path: "/b.dll".into(),
            enabled: false,
        });
        let saved = apply_trainer_draft(&base, &draft);
        assert_eq!(saved.trainer.path, "/new.exe");
        assert_eq!(saved.injection.dll_paths, ["/a.dll", "/b.dll"]);
        assert_eq!(saved.injection.inject_on_launch, [true, false]);
        // Unrelated sections are untouched.
        assert_eq!(saved.game.name, base.game.name);
    }

    #[test]
    fn keep_mine_keeps_outside_trainer_edits_to_unedited_fields() {
        let base = profile();
        let mut disk = base.clone();
        disk.trainer.path = "/outside.exe".into();
        disk.trainer.trainer_type = "aurora".into();
        let mut draft = trainer_draft_of(&base);
        draft.injection.timeout_ms = 2500;
        let merged = apply_trainer_draft_onto(&disk, &base, &draft);
        assert_eq!(
            merged.trainer.path, "/outside.exe",
            "unedited field keeps disk value"
        );
        assert_eq!(merged.trainer.trainer_type, "aurora");
        assert_eq!(merged.injection.timeout_ms, 2500);
    }

    #[test]
    fn keep_mine_keeps_outside_injection_edits_to_unedited_fields() {
        let base = profile();
        let mut disk = base.clone();
        disk.injection.method = crosshook_core::profile::InjectionMethod::ManualMap;
        let mut draft = trainer_draft_of(&base);
        draft.injection.timeout_ms = 2500;
        let merged = apply_trainer_draft_onto(&disk, &base, &draft);
        assert_eq!(
            merged.injection.method,
            crosshook_core::profile::InjectionMethod::ManualMap,
            "unedited injection field keeps the outside value"
        );
        assert_eq!(merged.injection.timeout_ms, 2500);
        assert_eq!(merged.injection.loaded_hooks.len(), 1);
    }

    #[test]
    fn an_untouched_inherited_gamescope_is_not_materialized() {
        let mut base = profile();
        base.launch.gamescope.enabled = true;
        base.launch.gamescope.internal_width = Some(1920);
        // No trainer override: the shown config is game-derived.
        let draft = trainer_draft_of(&base);
        assert!(draft.gamescope_enabled && draft.gamescope_from_game);
        let saved = apply_trainer_draft(&base, &draft);
        assert_eq!(
            saved.launch.trainer_gamescope.internal_width, None,
            "an untouched save keeps the trainer config inherited"
        );
        let mut toggled = draft.clone();
        toggled.gamescope_enabled = false;
        let saved = apply_trainer_draft(&base, &toggled);
        assert_eq!(
            saved.launch.trainer_gamescope.internal_width,
            Some(1920),
            "toggling materializes the shown config as the trainer override"
        );
        assert!(!saved.launch.trainer_gamescope.enabled);
    }

    #[test]
    fn draft_revision_changes_with_the_draft() {
        let base = ProfileBase(profile());
        let draft = trainer_draft_of(&base.0);
        let mut edited = draft.clone();
        edited.injection.timeout_ms = 99;
        assert_ne!(
            trainer_draft_revision(&base, &draft),
            trainer_draft_revision(&base, &edited)
        );
        assert_eq!(
            trainer_loaded_revision(&base),
            trainer_draft_revision(&base, &draft),
            "an unedited draft hashes to the loaded revision"
        );
        let _ = InjectionConfig::default();
    }
}
