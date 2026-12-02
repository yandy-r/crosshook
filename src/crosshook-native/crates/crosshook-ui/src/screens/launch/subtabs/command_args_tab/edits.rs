//! The Command Arguments sub-tab's edits: what the controls change and how a
//! change is reported to the autosave.

use crosshook_view_model::launch::options::command_args::CustomTokensIntent;
use crosshook_view_model::ViewModel as _;

use super::*;

impl CommandArgsTab {
    /// Replaces the token rows with `args` unless they already stand for them
    /// (a blank row being retyped, padding), so typing goes on in the same
    /// inputs; inputs of rows that are gone are dropped.
    pub(super) fn reseed_tokens(&mut self, args: &[String]) {
        if self.tokens.stands_for(args) {
            return;
        }
        self.tokens
            .reduce(CustomTokensIntent::Reseed(args.to_vec()));
        let rows = self.tokens.rows();
        self.inputs
            .retain(|(id, _)| rows.iter().any(|row| row.id == *id));
    }

    pub(super) fn normalized(&self, args: &CommandArgs) -> CommandArgs {
        args.normalized_for_save(self.catalog.as_deref())
    }

    /// The record to write, normalized, or `None` while a token is invalid.
    pub(super) fn edited_record(&self) -> Option<CommandArgs> {
        self.record.as_ref()?;
        let custom_args = self.tokens.pending()?;
        Some(self.normalized(&CommandArgs {
            enabled_argument_ids: self.enabled.clone(),
            custom_args,
        }))
    }

    /// Reports the edited record to the autosave once it changed.
    pub(super) fn report(&mut self, cx: &mut Context<Self>) {
        let (Some(base), Some(record)) = (self.base.as_ref(), self.edited_record()) else {
            cx.notify();
            return;
        };
        if self.pending.as_ref() == Some(&record) {
            cx.notify();
            return;
        }
        let revision = command_args_revision(base, &record);
        self.pending = Some(record);
        self.section_edited(AutosaveSection::CommandArguments, revision, cx);
    }

    /// The user set argument `id` to `next`.
    pub fn toggle(&mut self, id: &str, next: bool, cx: &mut Context<Self>) {
        // Nothing is loaded yet (or the load failed): a click would be lost.
        if self.record.is_none() {
            return;
        }
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        match catalog.toggle(&self.enabled, id, next) {
            Ok(ids) => {
                self.blocked = None;
                self.enabled = ids;
                self.report(cx);
            }
            Err(blocked) => {
                self.blocked = Some(blocked);
                cx.notify();
            }
        }
    }

    /// The user typed into custom token `row`.
    pub fn set_token(&mut self, row: u64, value: String, cx: &mut Context<Self>) {
        self.blocked = None;
        self.tokens
            .reduce(CustomTokensIntent::Set { id: row, value });
        self.report(cx);
    }

    /// "Add token".
    pub fn add_token(&mut self, cx: &mut Context<Self>) {
        self.blocked = None;
        self.tokens.reduce(CustomTokensIntent::Add);
        self.report(cx);
    }

    /// "Remove" on custom token `row`.
    pub fn remove_token(&mut self, row: u64, cx: &mut Context<Self>) {
        self.blocked = None;
        self.tokens.reduce(CustomTokensIntent::Remove { id: row });
        self.inputs.retain(|(id, _)| *id != row);
        self.report(cx);
    }

    /// "Up" / "Down" on custom token `row`.
    pub fn move_token(&mut self, row: u64, up: bool, cx: &mut Context<Self>) {
        self.blocked = None;
        if !self
            .tokens
            .reduce(CustomTokensIntent::Move { id: row, up })
            .is_empty()
        {
            self.report(cx);
        }
    }

    /// The user chose a detail-level tab.
    pub fn select_section(&mut self, section: ArgSection, cx: &mut Context<Self>) {
        self.section = section;
        cx.notify();
    }

    /// The input of custom token `row`, created on first draw.
    pub(crate) fn token_input(
        &mut self,
        row: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextInputState> {
        if let Some((_, input)) = self.inputs.iter().find(|(id, _)| *id == row) {
            return input.clone();
        }
        let input = cx.new(|cx| TextInputState::new(window, cx));
        self.inputs.push((row, input.clone()));
        input
    }

    pub(super) fn finish_save(
        &mut self,
        id: SaveId,
        written: CommandArgs,
        outcome: CommandArgsSaveOutcome,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            CommandArgsSaveOutcome::Committed { loaded, revision } => {
                self.section_committed(
                    id,
                    revision,
                    |tab, _| {
                        // Only a current write cancels an older load (see the
                        // Environment tab).
                        tab.load_generation += 1;
                        tab.loading = false;
                        tab.adopt_committed(*loaded, &written);
                    },
                    cx,
                );
            }
            CommandArgsSaveOutcome::ChangedOnDisk { revision } => {
                self.section_changed_on_disk(id, revision, cx);
            }
            CommandArgsSaveOutcome::Failed(error) => self.section_failed(id, error, cx),
        }
    }

    /// Adopts a committed write's re-read base; edits made meanwhile stay.
    pub(super) fn adopt_committed(&mut self, load: CommandArgsLoad, written: &CommandArgs) {
        // The record still shows what this write sent: adopt the file. An
        // edit made meanwhile (reported or not) stays and saves next.
        let stands = self.edited_record().as_ref() == Some(written);
        self.base = Some(load.base);
        if stands {
            self.enabled = load.args.enabled_argument_ids.clone();
            self.reseed_tokens(&load.args.custom_args);
            self.pending = Some(self.normalized(&load.args));
        }
        self.record = Some(load.args);
    }
}
