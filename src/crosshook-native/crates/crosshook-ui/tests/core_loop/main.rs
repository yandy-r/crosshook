//! Core-loop parity and interaction tests (M2-09, YAN-821): the production
//! shell over fixture stores with a fake launch runner, against the React
//! (Classic) oracle.
//!
//! - `library`: the favorite heart and the filter chips, search, and rename,
//!   duplicate and delete from the card context menu.
//! - `hero`: opening a card, Back, cycling the tabs, the Trainer tab's inline
//!   edit and injection tail, and the Profiles tab.
//! - `launch`: launch, logs, exit, the diagnostic and preview modals, reset.
//! - `exchange`: Mark Known-Good from the Hero Detail header.
//! - `focus`: focus stays on Launch Game while the game runs.
//! - `onboarding`: the setup wizard's entry points (YAN-870): first run, Library Add game
//!   through a real save, and Settings > General.
//!
//! Every flow that saves compares the profile TOML and metadata with a Classic
//! twin fixture (see `support`). Creating a profile and the export and import
//! actions live in the profile workspace and are covered by the
//! `profile_editor`, `profile_workspace` and `profile_exchange` suites on the
//! same fixture stores; the shell mounts that workspace in Hero Detail's
//! Profiles tab.
//!
//! Two known gaps are pinned by tests named `…_until_yan_2791` (decided to
//! match Classic; flip them when that change lands).

// Test driver: fixture files and waiting on the app runtime from test
// threads, never a UI thread.
#![allow(clippy::disallowed_methods)]

mod exchange;
mod focus;
mod hero;
mod install;
mod launch;
mod library;
mod onboarding;
mod support;
