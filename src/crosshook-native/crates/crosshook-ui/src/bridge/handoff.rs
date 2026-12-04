//! "Open in Classic UI": hands the single instance to the Classic binary and exits.
//!
//! Classic is started from the directory this binary runs from (`/app/bin` in the Flatpak, the
//! cargo target directory or `DIST_DIR` in development), never looked up on `PATH`: there it is
//! `crosshook-classic` in the Flatpak (M5-06) and the cargo target name `crosshook-native`
//! elsewhere. In the Flatpak `crosshook-native` is the shim that starts this binary, so that
//! name counts only when it is an ELF executable, never a script. It is
//! an in-sandbox subprocess, so the ADR-0001 host gateway does not apply. The loader variables
//! this process changed for its own renderer get the user's values back (or are removed), so
//! Classic's WebKitGTK picks its GPU the usual way. A [`ClassicTarget`] becomes the one
//! `--route` argument; a target Classic could not open is dropped, so Classic starts on its
//! Library.

use std::path::{Path, PathBuf};
use std::process::Command;

use crosshook_app::instance_lock::HandoffError;
use crosshook_app::start_route::{StartRoute, StartTab};
use crosshook_view_model::hero::HeroTab;

use super::gpui_tokio::Tokio;
use super::renderer_policy::inherited_env_restore;
use super::runtime;
use super::session::Session;
use crate::platform::renderer::{
    RendererPlan, FALLBACK_ATTEMPT_ENV, FALLBACK_AUTO_ENV, FALLBACK_REASON_ENV,
};

/// File name of the Classic binary in the Flatpak (`/app/bin`).
pub const CLASSIC_BINARY: &str = "crosshook-classic";
/// Cargo target name of the Classic binary, which the Flatpak reuses for its shim.
pub const CLASSIC_TARGET_BINARY: &str = "crosshook-native";
/// First bytes of an ELF file.
const ELF_MAGIC: &[u8; 4] = b"\x7fELF";

/// The Hero Detail page Classic opens at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassicTarget {
    /// Library card of the game.
    pub profile: String,
    /// Tab shown.
    pub tab: HeroTab,
}

impl ClassicTarget {
    /// The start route, unless the profile name is one Classic would reject.
    fn route(&self) -> Option<StartRoute> {
        let route = StartRoute::hero(&self.profile, start_tab(self.tab));
        if route.is_none() {
            tracing::warn!("Classic opens on its Library: the game's name is not a valid route");
        }
        route
    }
}

fn start_tab(tab: HeroTab) -> StartTab {
    match tab {
        HeroTab::Overview => StartTab::Overview,
        HeroTab::Profiles => StartTab::Profiles,
        HeroTab::LaunchOptions => StartTab::LaunchOptions,
        HeroTab::Trainer => StartTab::Trainer,
        HeroTab::History => StartTab::History,
        HeroTab::Compatibility => StartTab::Compatibility,
    }
}

/// The Classic binary next to `exe`, if it exists: [`CLASSIC_BINARY`], else an ELF
/// [`CLASSIC_TARGET_BINARY`] (never the Flatpak shim, which would start the native UI again).
/// Blocking file reads: called only from the tokio task in [`open_classic`].
#[allow(clippy::disallowed_methods)]
fn classic_binary(exe: &Path) -> Option<PathBuf> {
    let classic = exe.with_file_name(CLASSIC_BINARY);
    if classic.is_file() {
        return Some(classic);
    }
    let target = exe.with_file_name(CLASSIC_TARGET_BINARY);
    is_elf(&target).then_some(target)
}

/// Whether `path` is a regular file that starts with the ELF magic.
#[allow(clippy::disallowed_methods)]
fn is_elf(path: &Path) -> bool {
    use std::io::Read as _;
    let mut magic = [0_u8; 4];
    path.is_file()
        && std::fs::File::open(path)
            .and_then(|mut file| file.read_exact(&mut magic))
            .is_ok()
        && &magic == ELF_MAGIC
}

/// Starts the handoff; Classic opens at `target`, or on its Library without one. On success gpui
/// quits (the usual bounded shutdown follows and the lock passes to Classic when this process
/// exits); on failure `on_error` gets a message to show and the native UI keeps running with the
/// lock.
pub fn open_classic(
    session: &Session,
    target: Option<ClassicTarget>,
    cx: &mut gpui::App,
    on_error: impl FnOnce(String, &mut gpui::App) + 'static,
) {
    let app = session.app().clone();
    let plan = session.plan().clone();
    let task = Tokio::spawn(cx, async move {
        runtime::assert_off_ui_thread();
        let exe = std::env::current_exe().map_err(|error| {
            tracing::warn!(%error, "current executable unknown; cannot find Classic");
            "CrossHook could not find its own location.".to_owned()
        })?;
        let classic = classic_binary(&exe).ok_or_else(|| {
            tracing::warn!(dir = ?exe.parent(), "Classic binary not found next to crosshook-ui");
            "The Classic UI is not installed next to the native preview.".to_owned()
        })?;
        let command = classic_command(classic, &plan, target.as_ref());
        match app.instance().release_and_handoff(command).await {
            Ok(child) => {
                tracing::info!(pid = child.id(), "handed the instance to Classic; exiting");
                Ok(())
            }
            Err(HandoffError::AlreadyPending) => Ok(()),
            Err(error) => {
                tracing::warn!(%error, "handoff to Classic failed");
                Err(match error {
                    HandoffError::NotHeld => {
                        "Another CrossHook owns this session, so Classic cannot take over."
                            .to_owned()
                    }
                    _ => "The Classic UI could not be started.".to_owned(),
                })
            }
        }
    });
    cx.spawn(async move |cx| {
        let result = task
            .await
            .unwrap_or_else(|_| Err("The Classic UI could not be started.".to_owned()));
        cx.update(|cx| match result {
            Ok(()) => cx.quit(),
            Err(message) => on_error(message, cx),
        });
    })
    .detach();
}

/// The command that starts Classic: no renderer fallback markers, and the
/// user's own value (or none) of every loader variable this process changed, and the start route
/// of `target` (one argv element, no shell).
fn classic_command(
    classic: PathBuf,
    plan: &RendererPlan,
    target: Option<&ClassicTarget>,
) -> Command {
    let mut command = Command::new(classic);
    command
        .env_remove(FALLBACK_ATTEMPT_ENV)
        .env_remove(FALLBACK_REASON_ENV)
        .env_remove(FALLBACK_AUTO_ENV);
    if let Some(route) = target.and_then(ClassicTarget::route) {
        command.arg(route.to_arg());
    }
    inherited_env_restore(plan).apply_std(&mut command);
    command
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // test fixtures, never on a UI thread
mod tests {
    use super::*;
    use std::ffi::OsStr;

    use crate::platform::renderer::{apply, loader, EnvAccess, FileProbe, RendererInputs};

    struct Env(std::collections::BTreeMap<String, String>);
    impl EnvAccess for Env {
        fn get(&self, key: &str) -> Option<std::ffi::OsString> {
            self.0.get(key).map(Into::into)
        }
        fn set(&mut self, key: &str, value: &str) {
            self.0.insert(key.to_owned(), value.to_owned());
        }
        fn remove(&mut self, key: &str) {
            self.0.remove(key);
        }
    }
    struct AllFiles;
    impl FileProbe for AllFiles {
        fn is_file(&self, _: &Path) -> bool {
            true
        }
    }

    #[test]
    fn classic_gets_the_user_loader_env_back_after_llvmpipe_gl() {
        let mut env = Env(
            [(loader::VK_ICD_FILENAMES.to_owned(), "/user.json".to_owned())]
                .into_iter()
                .collect(),
        );
        let inputs = RendererInputs {
            flag: Some("llvmpipe-gl".into()),
            ..RendererInputs::default()
        };
        // An exported Vulkan list keeps both Vulkan keys; force the change
        // through a fallback marker so the user's value is overridden.
        env.set(
            crate::platform::renderer::FALLBACK_ATTEMPT_ENV,
            "llvmpipe-gl",
        );
        let plan = apply(&inputs, &mut env, &AllFiles);
        assert_eq!(env.0[loader::VK_ICD_FILENAMES], "/dev/null");
        let command = classic_command(PathBuf::from("/app/bin/crosshook-classic"), &plan, None);
        let envs: Vec<(&OsStr, Option<&OsStr>)> = command.get_envs().collect();
        let value = |key: &str| {
            envs.iter()
                .find(|(k, _)| *k == OsStr::new(key))
                .map(|(_, v)| *v)
        };
        assert_eq!(
            value(loader::VK_ICD_FILENAMES),
            Some(Some(OsStr::new("/user.json")))
        );
        for removed in [
            loader::VK_DRIVER_FILES,
            loader::EGL_VENDOR_FILES,
            loader::LIBGL_ALWAYS_SOFTWARE,
            FALLBACK_ATTEMPT_ENV,
            FALLBACK_REASON_ENV,
        ] {
            assert_eq!(value(removed), Some(None), "{removed}");
        }
    }

    fn route_args(target: Option<(&str, HeroTab)>) -> Vec<std::ffi::OsString> {
        let target = target.map(|(profile, tab)| ClassicTarget {
            profile: profile.to_owned(),
            tab,
        });
        let mut env = Env(Default::default());
        let plan = apply(&RendererInputs::default(), &mut env, &AllFiles);
        classic_command("/app/bin/crosshook-classic".into(), &plan, target.as_ref())
            .get_args()
            .map(OsStr::to_owned)
            .collect()
    }

    #[test]
    fn classic_gets_the_game_and_tab_as_one_argument() {
        for tab in HeroTab::ALL {
            let args = route_args(Some(("Ori & Will; $(id)", tab)));
            let expected = format!("--route=hero:Ori & Will; $(id):{}", tab.id());
            assert_eq!(args, [expected.as_str()]);
            let parsed = StartRoute::from_args(args).expect("Classic accepts it");
            assert_eq!(parsed.profile(), "Ori & Will; $(id)");
            assert_eq!(parsed.tab().id(), tab.id());
        }
        assert!(route_args(None).is_empty());
        assert!(route_args(Some(("../etc", HeroTab::Trainer))).is_empty());
    }

    #[test]
    fn classic_is_found_only_next_to_the_executable() {
        let dir = tempfile::tempdir().expect("tempdir");
        let exe = dir.path().join("crosshook-ui");
        assert_eq!(classic_binary(&exe), None);
        std::fs::write(dir.path().join(CLASSIC_BINARY), b"").expect("write");
        assert_eq!(classic_binary(&exe), Some(dir.path().join(CLASSIC_BINARY)));
    }

    #[test]
    fn the_flatpak_shim_is_never_taken_for_classic() {
        let dir = tempfile::tempdir().expect("tempdir");
        let exe = dir.path().join("crosshook-ui");
        let target = dir.path().join(CLASSIC_TARGET_BINARY);
        std::fs::write(&target, b"#!/bin/sh\nexec /app/bin/crosshook-ui \"$@\"\n").expect("write");
        assert_eq!(classic_binary(&exe), None, "the shim is a script");
        std::fs::write(&target, b"\x7fELF\x02\x01").expect("write");
        assert_eq!(
            classic_binary(&exe),
            Some(target.clone()),
            "a development build"
        );
        std::fs::write(dir.path().join(CLASSIC_BINARY), b"").expect("write");
        assert_eq!(
            classic_binary(&exe),
            Some(dir.path().join(CLASSIC_BINARY)),
            "the Flatpak name wins"
        );
    }
}
