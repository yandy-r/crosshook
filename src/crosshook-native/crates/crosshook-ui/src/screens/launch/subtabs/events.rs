//! How [`LaunchSubTabs`] reacts to the app: profile events, launch
//! warnings, the session reset, and the host's autosave hooks (flush,
//! settle, Retry and Resolve across the autosaved tabs).

use super::*;

impl LaunchSubTabs {
    /// An app event: `ProfilesChanged` for the shown profile (or a
    /// conservative resync of every profile) refetches a clean Environment
    /// record and re-runs the readiness check (the trainer type or a path can
    /// change while the name, method and trainer path stay), as does
    /// `Resync`. Favourite toggles change no content and are ignored.
    pub fn on_ui_event(&mut self, event: &UiEvent, cx: &mut Context<Self>) {
        if self.profile.is_none() {
            return;
        }
        let shown = self.profile.as_ref().map(|profile| profile.name.as_str());
        match event {
            UiEvent::Resync => {
                self.refresh_sections(cx);
                self.offline.update(cx, offline_tab::OfflineTab::recheck);
            }
            UiEvent::ProfilesChanged {
                names,
                favorite_only: false,
            } if names.is_empty() || names.iter().any(|name| Some(name.as_str()) == shown) => {
                self.refresh_sections(cx);
                self.offline.update(cx, offline_tab::OfflineTab::recheck);
            }
            _ => {}
        }
    }

    /// Refetches the clean autosaved sections and recomputes the Steam line.
    pub(super) fn refresh_sections(&mut self, cx: &mut Context<Self>) {
        self.environment
            .update(cx, environment_tab::EnvironmentTab::refresh_if_clean);
        self.command_args
            .update(cx, command_args_tab::CommandArgsTab::refresh_if_clean);
        self.optimizations
            .update(cx, optimizations_tab::OptimizationsTab::refresh_if_clean);
        self.mangohud
            .update(cx, mangohud_tab::MangoHudTab::refresh_if_clean);
        self.gamescope
            .update(cx, gamescope_tab::GamescopeTab::refresh_if_clean);
        self.steam_options
            .update(cx, steam_options_tab::SteamOptionsTab::refresh);
    }

    /// A revision-bearing profile change from the event bus, for the
    /// autosaved tabs' machines (each recognises its own echo).
    pub fn on_external_change(&mut self, change: ExternalChange, cx: &mut Context<Self>) {
        self.environment
            .update(cx, |tab, cx| tab.on_external_change(change.clone(), cx));
        self.command_args
            .update(cx, |tab, cx| tab.on_external_change(change.clone(), cx));
        self.optimizations
            .update(cx, |tab, cx| tab.on_external_change(change.clone(), cx));
        self.mangohud
            .update(cx, |tab, cx| tab.on_external_change(change.clone(), cx));
        self.gamescope
            .update(cx, |tab, cx| tab.on_external_change(change, cx));
    }

    /// A launch of the shown profile started with `warnings`.
    pub fn on_launch_warnings(&mut self, warnings: &[LaunchWarning], cx: &mut Context<Self>) {
        self.offline
            .update(cx, |tab, cx| tab.set_launch_warnings(warnings.to_vec(), cx));
    }

    /// The sessions were reset: the Offline tab's warnings clear.
    pub fn on_sessions_reset(&mut self, cx: &mut Context<Self>) {
        self.offline.update(cx, offline_tab::OfflineTab::clear);
    }

    /// Whether an autosaved tab has edits waiting to be written, including
    /// Environment rows that have not reported an edit on blur yet.
    pub fn has_unsaved(&self, cx: &App) -> bool {
        let environment = self.environment.read(cx);
        environment.has_unsaved()
            || environment.has_pending_row_write()
            || self.command_args.read(cx).has_unsaved()
            || self.optimizations.read(cx).has_unsaved()
            || self.mangohud.read(cx).has_unsaved()
            || self.gamescope.read(cx).has_unsaved()
    }

    /// Whether a typed Environment edit needs correction before it can be saved.
    pub fn has_invalid_row_edits(&self, cx: &App) -> bool {
        self.environment.read(cx).has_invalid_row_edits()
    }

    /// Writes pending edits now (a profile switch, the Classic handoff).
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        self.environment
            .update(cx, environment_tab::EnvironmentTab::flush);
        self.command_args
            .update(cx, command_args_tab::CommandArgsTab::flush);
        self.optimizations
            .update(cx, optimizations_tab::OptimizationsTab::flush);
        self.mangohud.update(cx, mangohud_tab::MangoHudTab::flush);
        self.gamescope
            .update(cx, gamescope_tab::GamescopeTab::flush);
    }

    /// Drops the section drafts and queued autosaves before the window closes.
    pub fn discard_for_close(&mut self, cx: &mut Context<Self>) {
        self.environment
            .update(cx, environment_tab::EnvironmentTab::clear_now);
        self.command_args
            .update(cx, command_args_tab::CommandArgsTab::clear_now);
        self.optimizations
            .update(cx, optimizations_tab::OptimizationsTab::clear_now);
        self.mangohud
            .update(cx, mangohud_tab::MangoHudTab::clear_now);
        self.gamescope
            .update(cx, gamescope_tab::GamescopeTab::clear_now);
    }

    /// Flushes, then runs `then` once every autosaved tab settles (committed
    /// or definitively failed); `then` gets `true` when every edit is on disk.
    pub fn settle_then(&mut self, then: Rc<dyn Fn(bool, &mut App)>, cx: &mut Context<Self>) {
        let state = Rc::new(std::cell::Cell::new((5_u8, true)));
        let each = {
            let then = then.clone();
            Rc::new(move |ok: bool, cx: &mut App| {
                let (left, all) = state.get();
                state.set((left - 1, all && ok));
                if left == 1 {
                    then(all && ok, cx);
                }
            }) as Rc<dyn Fn(bool, &mut App)>
        };
        let second = each.clone();
        let third = each.clone();
        let fourth = each.clone();
        let fifth = each.clone();
        self.environment
            .update(cx, |tab, cx| tab.settle_then(each, cx));
        self.command_args
            .update(cx, |tab, cx| tab.settle_then(second, cx));
        self.optimizations
            .update(cx, |tab, cx| tab.settle_then(third, cx));
        self.mangohud
            .update(cx, |tab, cx| tab.settle_then(fourth, cx));
        self.gamescope
            .update(cx, |tab, cx| tab.settle_then(fifth, cx));
    }

    /// Whether an autosaved tab holds a conflict that waits for the user.
    pub fn has_conflict(&self, cx: &App) -> bool {
        self.environment.read(cx).conflict()
            || self.command_args.read(cx).conflict()
            || self.optimizations.read(cx).conflict()
            || self.mangohud.read(cx).conflict()
            || self.gamescope.read(cx).conflict()
    }

    /// Resolves every open conflict the same way (the window close prompt):
    /// `keep_mine` writes the edits over the newer file, otherwise the file
    /// is reloaded and the edits dropped.
    pub fn resolve_conflicts(&mut self, keep_mine: bool, cx: &mut Context<Self>) {
        if self.environment.read(cx).conflict() {
            self.environment
                .update(cx, |tab, cx| tab.resolve_conflict(keep_mine, cx));
        }
        if self.command_args.read(cx).conflict() {
            self.command_args
                .update(cx, |tab, cx| tab.resolve_conflict(keep_mine, cx));
        }
        if self.optimizations.read(cx).conflict() {
            self.optimizations
                .update(cx, |tab, cx| tab.resolve_conflict(keep_mine, cx));
        }
        if self.mangohud.read(cx).conflict() {
            self.mangohud
                .update(cx, |tab, cx| tab.resolve_conflict(keep_mine, cx));
        }
        if self.gamescope.read(cx).conflict() {
            self.gamescope
                .update(cx, |tab, cx| tab.resolve_conflict(keep_mine, cx));
        }
    }

    /// Whether an autosaved tab's last write failed (a conflict aside).
    pub fn has_failed(&self, cx: &App) -> bool {
        chip::parts(self, cx).iter().any(failed)
    }

    /// Retries every tab whose last write failed (the window close prompt).
    pub fn retry_failed(&mut self, cx: &mut Context<Self>) {
        for part in chip::parts(self, cx).iter().filter(|part| failed(part)) {
            self.retry_section(part.owner, cx);
        }
    }

    /// The chip's Retry, for the section that owns the chip.
    pub(super) fn retry(&mut self, cx: &mut Context<Self>) {
        if let Some(owner) = chip::read(self, cx).owner {
            self.retry_section(owner, cx);
        }
    }

    /// Retries `owner`'s write.
    fn retry_section(&mut self, owner: ChipOwner, cx: &mut Context<Self>) {
        match owner {
            ChipOwner::Environment => self
                .environment
                .update(cx, environment_tab::EnvironmentTab::retry),
            ChipOwner::CommandArguments => self
                .command_args
                .update(cx, command_args_tab::CommandArgsTab::retry),
            ChipOwner::Optimizations => self
                .optimizations
                .update(cx, optimizations_tab::OptimizationsTab::retry),
            ChipOwner::MangoHud => self.mangohud.update(cx, mangohud_tab::MangoHudTab::retry),
            ChipOwner::Gamescope => self
                .gamescope
                .update(cx, gamescope_tab::GamescopeTab::retry),
        }
    }

    /// The chip's Resolve: the Environment tab's conflict prompt, or the
    /// Command Arguments, Optimizations, MangoHud or Gamescope tab, whose
    /// body offers the choice.
    pub(super) fn show_conflict(&mut self, cx: &mut Context<Self>) {
        match chip::read(self, cx).owner {
            Some(ChipOwner::Environment) => self
                .environment
                .update(cx, environment_tab::EnvironmentTab::show_conflict),
            Some(ChipOwner::CommandArguments) => {
                self.select(LaunchSubTab::CommandArguments, cx);
            }
            Some(ChipOwner::Optimizations) => {
                self.select(LaunchSubTab::Optimizations, cx);
            }
            Some(ChipOwner::MangoHud) => self.select(LaunchSubTab::MangoHud, cx),
            Some(ChipOwner::Gamescope) => self.select(LaunchSubTab::Gamescope, cx),
            None => {}
        }
    }

    /// A change of an autosaved tab: speak the merged chip's new status
    /// through the polite region, refresh the Steam preview's inputs and redraw.
    pub(super) fn sections_changed(&mut self, cx: &mut Context<Self>) {
        let status = chip::read(self, cx).status;
        if status.tone == AutosaveTone::Idle {
            self.announced = None;
        } else {
            let message = AutosaveChip::message(&status);
            if self.announced.as_deref() != Some(message.as_str()) {
                if let Some(announcer) = self.host.announcer.as_ref() {
                    announcer.announce(&message, Politeness::Polite, cx);
                }
                self.announced = Some(message);
            }
        }
        self.sync_mangohud_overlay(cx);
        self.sync_steam_options(cx);
        cx.notify();
    }

    /// Tells the MangoHud tab whether the Optimizations draft (unsaved toggles
    /// included) enables the overlay; unknown while that tab holds another
    /// profile or has not loaded.
    pub(super) fn sync_mangohud_overlay(&mut self, cx: &mut Context<Self>) {
        let name = self.profile.as_ref().map(|profile| profile.name.as_str());
        let optimizations = self.optimizations.read(cx);
        let overlay = (name.is_some() && optimizations.profile() == name)
            .then(|| optimizations.current_ids())
            .flatten()
            .map(|ids| crosshook_view_model::launch::options::mangohud::overlay_enabled(&ids));
        self.mangohud
            .update(cx, |tab, cx| tab.set_overlay_enabled(overlay, cx));
    }

    /// Tells the Gamescope tab whether the session runs inside gamescope:
    /// the nag board's platform facts as last read (false before the first
    /// probe or without a board). Reads only; the board owns every probe.
    pub(super) fn sync_gamescope_session(&mut self, cx: &mut Context<Self>) {
        let inside = self.host.nags.as_ref().is_some_and(|board| {
            board
                .read(cx)
                .registry()
                .platform_status()
                .is_some_and(|status| status.gamescope)
        });
        self.gamescope
            .update(cx, |tab, cx| tab.set_inside_session(inside, cx));
    }

    /// Hands the Steam Options tab the profile with the other tabs' current records.
    pub(super) fn sync_steam_options(&mut self, cx: &mut Context<Self>) {
        // A tab still holding another profile (a deferred switch) lends no
        // record: the preview then uses the shown profile's saved one.
        let request = self.profile.as_ref().map(|profile| {
            let name = profile.name.as_str();
            let environment = self.environment.read(cx);
            let env_vars = (environment.profile() == Some(name)
                && environment.switching().is_none())
            .then(|| environment.current_record())
            .flatten();
            let args_tab = self.command_args.read(cx);
            let args = (args_tab.profile() == Some(name) && args_tab.switching().is_none())
                .then(|| args_tab.current())
                .flatten();
            let optimizations = self.optimizations.read(cx);
            let option_ids = (optimizations.profile() == Some(name))
                .then(|| optimizations.current_ids())
                .flatten();
            let gamescope_tab = self.gamescope.read(cx);
            let gamescope = (gamescope_tab.profile() == Some(name)
                && gamescope_tab.switching().is_none())
            .then(|| gamescope_tab.draft().cloned())
            .flatten();
            SteamPreviewRequest {
                name: profile.name.clone(),
                env_vars,
                args,
                option_ids,
                gamescope,
            }
        });
        self.steam_options
            .update(cx, |tab, cx| tab.sync(request, cx));
    }
}

/// Whether a chip part is a failed write (not a conflict).
fn failed(part: &chip::ChipPart) -> bool {
    part.status.tone == AutosaveTone::Error && !part.conflict
}
