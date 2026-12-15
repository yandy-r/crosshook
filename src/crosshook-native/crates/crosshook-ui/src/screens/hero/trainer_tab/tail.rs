//! The Trainer tab's injection-log tail: session updates scoped to the
//! displayed profile and its live trainer session.

use crate::bridge::SessionUpdate;
use crosshook_view_model::hero::{TailScope, TrainerTail};
use crosshook_view_model::library::SessionKind;
use crosshook_widgets::r#virtual::LogChunk;
use gpui::Context;

use super::TrainerTab;

impl TrainerTab {
    /// Feeds one session update: injection rows scoped to the displayed
    /// profile (and to the live trainer session, when one is noted) join
    /// the tail and the log view. Game log lines never reach here. An
    /// `Exited` for the noted session returns the tail to profile scope,
    /// keeping its rows.
    pub fn on_session_update(
        &mut self,
        session_id: &str,
        update: &SessionUpdate,
        cx: &mut Context<Self>,
    ) {
        if matches!(update, SessionUpdate::Exited { .. }) {
            if self.trainer_session.as_deref() == Some(session_id) {
                self.trainer_session = None;
            }
            return;
        }
        let Some(row) = update.injection_row(session_id) else {
            return;
        };
        // Only a row for the displayed profile itself may name the live
        // session; a foreign profile's row must not pin this tail to its
        // session before the profile filter rejects it.
        let profile_scope = TailScope {
            profile_name: self.tail_profile.clone(),
            session_id: None,
            session_kind: Some(SessionKind::Trainer),
        };
        if !TrainerTail::accepts(&profile_scope, &row) {
            return;
        }
        // The first matching injection names its (trainer) session live.
        // Before the tab knows its profile any row matches, so none may pin
        // the session: another profile's trainer would hide this one's rows.
        if self.trainer_session.is_none() && !self.tail_profile.is_empty() {
            self.trainer_session = Some(session_id.to_owned());
        }
        let scope = TailScope {
            profile_name: self.tail_profile.clone(),
            session_id: self.trainer_session.clone(),
            session_kind: Some(SessionKind::Trainer),
        };
        if self.tail.push(&scope, row.clone()) {
            self.log.push(LogChunk::Lines(vec![row.line_text()]));
            cx.notify();
        }
    }
}
