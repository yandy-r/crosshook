//! The onboarding wizard's entry points (YAN-870, M3-07) on the production shell over a fixture
//! app: the first-run open, its ordering with a startup dialog, Library "Add game" through a
//! real save, Settings > General "Run setup wizard" and the command palette's "Run setup wizard".
//!
//! The wizard itself (stages, validation, readiness) is covered by its screen tests. Here the
//! shell, the Library, Settings and the real services (`startup_snapshot`, `dismiss_onboarding`,
//! `ProfileWriter` through the editor) are real; only the readiness probe is silenced and the
//! editor's host lookups are answered locally (`isolated_editor_runner`).
//!
//! - `auto_load`: the startup report's auto-load profile selected in the Library (YAN-3103).
//! - `rig`: the shell over a fixture app, the gateable first-run read and the wizard walkers.
//! - `tests`: first run, Library Add game, Settings, the command palette.
//! - `startup_notice`: the wizard with a startup notice, and an entry opening it before the
//!   first-run answer.

mod auto_load;
mod rig;
mod startup_notice;
mod tests;
