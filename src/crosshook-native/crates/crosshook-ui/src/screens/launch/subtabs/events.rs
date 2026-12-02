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
        self.steam_options
            .update(cx, steam_options_tab::SteamOptionsTab::refresh);
    }

    /// A revision-bearing profile change from the event bus, for the
    /// autosaved tabs' machines (each recognises its own echo).
    pub fn on_external_change(&mut self, change: ExternalChange, cx: &mut Context<Self>) {
        self.environment
            .update(cx, |tab, cx| tab.on_external_change(change.clone(), cx));
        self.command_args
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

    /// Whether an autosaved tab has edits waiting to be written.
    pub fn has_unsaved(&self, cx: &App) -> bool {
        self.environment.read(cx).has_unsaved() || self.command_args.read(cx).has_unsaved()
    }

    /// Writes pending edits now (a profile switch, the Classic handoff).
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        self.environment
            .update(cx, environment_tab::EnvironmentTab::flush);
        self.command_args
            .update(cx, command_args_tab::CommandArgsTab::flush);
    }

    /// Flushes, then runs `then` once both autosaved tabs settle (committed
    /// or definitively failed); `then` gets `true` when every edit is on disk.
    pub fn settle_then(&mut self, then: Rc<dyn Fn(bool, &mut App)>, cx: &mut Context<Self>) {
        let state = Rc::new(std::cell::Cell::new((2_u8, true)));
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
        self.environment
            .update(cx, |tab, cx| tab.settle_then(each, cx));
        self.command_args
            .update(cx, |tab, cx| tab.settle_then(second, cx));
    }

    /// The chip's Retry, for the section that owns the chip.
    pub(super) fn retry(&mut self, cx: &mut Context<Self>) {
        match chip::read(&self.environment, &self.command_args, cx).owner {
            Some(ChipOwner::Environment) => self
                .environment
                .update(cx, environment_tab::EnvironmentTab::retry),
            Some(ChipOwner::CommandArguments) => self
                .command_args
                .update(cx, command_args_tab::CommandArgsTab::retry),
            None => {}
        }
    }

    /// The chip's Resolve: the Environment tab's conflict prompt, or the
    /// Command Arguments tab, whose body offers the choice.
    pub(super) fn show_conflict(&mut self, cx: &mut Context<Self>) {
        match chip::read(&self.environment, &self.command_args, cx).owner {
            Some(ChipOwner::Environment) => self
                .environment
                .update(cx, environment_tab::EnvironmentTab::show_conflict),
            Some(ChipOwner::CommandArguments) => {
                self.select(LaunchSubTab::CommandArguments, cx);
            }
            None => {}
        }
    }
}
