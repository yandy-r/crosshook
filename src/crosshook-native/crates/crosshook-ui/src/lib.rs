//! CrossHook's native UI on gpui (ADR-0006).
//!
//! Layering: `bridge` is the only module that reaches `crosshook-app` or
//! `crosshook-core`; `platform` holds toolkit glue with no app calls; `media`
//! holds cover art (textures, colours, placeholder) with no I/O; `app`
//! runs the gpui event loop; `input` turns controller events into navigation
//! intents; `shell` is the navigation shell (the root view); `screens`
//! holds ported screens.
//!
//! Not shipped yet: the Flatpak and launchers start Classic for now.

#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod a11y_support;
pub mod app;
mod bench;
pub mod bridge;
pub mod crash;
mod crash_notice;
pub mod format;
pub mod input;
pub mod media;
pub mod platform;
pub mod screens;
pub mod shell;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod theme;
pub mod widgets;
mod window_size;

use std::process::ExitCode;

use platform::cli::{usage, CliArgs};

/// Exit status for a usage error.
const EXIT_USAGE: u8 = 2;
/// Exit status when bootstrap failed.
const EXIT_FATAL: u8 = 1;

/// The `crosshook-ui` entry point: Phase A → Phase B → gpui event loop.
pub fn run(args: impl IntoIterator<Item = std::ffi::OsString>) -> ExitCode {
    // Before any thread or large allocation exists; logged once
    // tracing is up.
    let malloc_tuned = platform::allocator::tune();
    let cli = match CliArgs::parse(args) {
        Ok(cli) => cli,
        Err(error) => {
            eprintln!("crosshook-ui: {error}");
            return ExitCode::from(EXIT_USAGE);
        }
    };
    if cli.help {
        println!("{}", usage());
        return ExitCode::SUCCESS;
    }
    match bridge::start(&cli, bridge::StartOptions::production(), app::platform) {
        Ok((started, platform)) => {
            tracing::debug!(malloc_tuned, "glibc mmap threshold fixed for the native UI");
            let notice = bridge::install_crash_reporting(started.session());
            if cli.crash_test {
                crash::trigger_test_panic();
            }
            #[cfg(feature = "gallery")]
            let root = if let Some(profile) = cli.profile_editor.clone() {
                app::RootView::ProfileEditor(profile)
            } else if cli.gallery {
                app::RootView::Gallery
            } else {
                app::RootView::App
            };
            // Without the `gallery` feature the parser never sets `cli.gallery` or
            // `cli.profile_editor`.
            #[cfg(not(feature = "gallery"))]
            let root = app::RootView::App;
            app::run(platform, started, root, notice);
            ExitCode::SUCCESS
        }
        Err(bridge::StartError::AlreadyRunning) => match bridge::activate_running_instance() {
            Ok(message) => {
                eprintln!("{message}");
                ExitCode::SUCCESS
            }
            Err(message) => {
                eprintln!("{message}");
                ExitCode::from(EXIT_FATAL)
            }
        },
        Err(bridge::StartError::Fatal(message)) => {
            eprintln!("CrossHook could not start: {message}");
            ExitCode::from(EXIT_FATAL)
        }
    }
}

#[cfg(test)]
#[path = "../../../gpui-test-node.rs"]
mod gpui_test_node;
