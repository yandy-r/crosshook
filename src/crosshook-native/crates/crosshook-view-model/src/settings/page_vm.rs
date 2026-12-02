//! [`SettingsPageModel`]: drafts, baselines, per-section save state and
//! restart detection for the Settings page.

use std::collections::BTreeMap;

use super::page::SettingsSection;
use super::page_model::{
    parse_history_limit, parse_recent_limit, parse_scale, PageEffect, PageIntent, SaveId,
    SectionSave, SettingsDraft, SettingsEdit, SettingsPatch, SettingsSnapshot,
    PAGE_HISTORY_LIMIT_MESSAGE, PAGE_RECENT_LIMIT_MESSAGE, PAGE_SCALE_MESSAGE,
};
use crate::secret::Secret;
use crate::ViewModel;

/// Settings page view-model. Starts unloaded (defaults in memory); the
/// shell dispatches [`PageEffect::Load`] on mount and feeds the result
/// back as [`PageIntent::Loaded`] / [`PageIntent::LoadFailed`].
#[derive(Debug, Clone)]
pub struct SettingsPageModel {
    section: SettingsSection,
    snapshot: SettingsSnapshot,
    draft: SettingsDraft,
    saves: BTreeMap<SettingsSection, SectionSave>,
    field_errors: BTreeMap<&'static str, &'static str>,
    save_seq: u64,
    pending: BTreeMap<SettingsSection, SaveId>,
    /// Patch of each in-flight save, merged in emission order. Patches
    /// are diffed against baseline + in-flight, so reverting a field
    /// while its save is debounced still emits the reverted value and
    /// the final draft wins (Codex P2).
    inflight: BTreeMap<SettingsSection, SettingsPatch>,
    steam_key_error: Option<String>,
    steam_key_notice: Option<&'static str>,
    notice: Option<String>,
    load_error: Option<String>,
    loaded: bool,
}

impl Default for SettingsPageModel {
    fn default() -> Self {
        Self::new()
    }
}

impl SettingsPageModel {
    /// Starts on General with default drafts, not yet loaded.
    pub fn new() -> Self {
        let snapshot = SettingsSnapshot::default();
        Self {
            section: SettingsSection::General,
            draft: SettingsDraft::from_snapshot(&snapshot),
            snapshot,
            saves: BTreeMap::new(),
            field_errors: BTreeMap::new(),
            save_seq: 0,
            pending: BTreeMap::new(),
            inflight: BTreeMap::new(),
            steam_key_error: None,
            steam_key_notice: None,
            notice: None,
            load_error: None,
            loaded: false,
        }
    }

    /// Currently shown section.
    pub fn section(&self) -> SettingsSection {
        self.section
    }

    /// Baseline snapshot (last loaded or last saved state).
    pub fn snapshot(&self) -> &SettingsSnapshot {
        &self.snapshot
    }

    /// Current draft values.
    pub fn draft(&self) -> &SettingsDraft {
        &self.draft
    }

    /// Whether the first load has landed (success or failure).
    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// Load failure banner text, when loading failed.
    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    /// Transient page notice (layout reset, recent files cleared).
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// Save state of one section.
    pub fn save_state(&self, section: SettingsSection) -> SectionSave {
        self.saves.get(&section).cloned().unwrap_or_default()
    }

    /// Client validation message for a field id, when shown.
    pub fn field_error(&self, field: &'static str) -> Option<&'static str> {
        self.field_errors.get(field).copied()
    }

    /// SteamGridDB save error, when the last key save failed.
    pub fn steam_key_error(&self) -> Option<&str> {
        self.steam_key_error.as_deref()
    }

    /// SteamGridDB confirmation (`"API key saved."` / `"API key cleared."`).
    pub fn steam_key_notice(&self) -> Option<&'static str> {
        self.steam_key_notice
    }

    /// Whether the renderer draft differs from the running renderer, so
    /// a restart is needed. An active flag/env override also needs the
    /// banner: the persisted value cannot apply while it wins.
    pub fn renderer_restart_needed(&self) -> bool {
        self.draft.renderer != self.snapshot.renderer.effective
            || self.snapshot.renderer.source.overrides_settings()
                && self.draft.renderer != self.snapshot.renderer.persisted
    }

    /// Whether the profiles-directory draft needs a restart: the typed
    /// directory differs from the stored one, or the stored one already
    /// resolves away from the active directory.
    pub fn profiles_restart_needed(&self) -> bool {
        self.draft.profiles_directory.trim() != self.snapshot.profiles_directory.trim()
            || self.snapshot.profiles_requires_restart
    }

    /// Whether any restart banner should show.
    pub fn restart_needed(&self) -> bool {
        self.renderer_restart_needed() || self.profiles_restart_needed()
    }

    /// Patch of one section's changed, valid fields; `None` when the
    /// section is pristine or a field fails client validation (the error
    /// is recorded for the view instead).
    /// Applies an in-flight patch to a snapshot copy, giving the values
    /// the store will hold once pending saves land.
    fn apply_inflight(base: &mut SettingsSnapshot, patch: &SettingsPatch) {
        if let Some(v) = patch.auto_load_last_profile {
            base.auto_load_last_profile = v;
        }
        if let Some(v) = &patch.default_proton_path {
            base.default_proton_path = v.clone();
        }
        if let Some(v) = &patch.default_launch_method {
            base.default_launch_method = v.clone();
        }
        if let Some(v) = &patch.default_bundled_preset_id {
            base.default_bundled_preset_id = v.clone();
        }
        if let Some(v) = &patch.default_trainer_loading_mode {
            base.default_trainer_loading_mode = v.clone();
        }
        if let Some(v) = patch.runner {
            base.runner = v;
        }
        if let Some(v) = patch.umu_lookup_enabled {
            base.umu_lookup_enabled = v;
        }
        if let Some(v) = &patch.proton_provider {
            base.proton_provider = v.clone();
        }
        if let Some(v) = &patch.proton_install_root {
            base.proton_install_root = v.clone();
        }
        if let Some(v) = patch.proton_include_prereleases {
            base.proton_include_prereleases = v;
        }
        if let Some(v) = patch.proton_auto_suggest {
            base.proton_auto_suggest = v;
        }
        if let Some(v) = &patch.proton_binary_path {
            base.proton_binary_path = v.clone();
        }
        if let Some(v) = patch.ui_scale {
            base.ui_scale = v;
        }
        if let Some(v) = patch.density {
            base.density = v;
        }
        if let Some(v) = patch.renderer {
            base.renderer.persisted = v;
        }
        if let Some(v) = patch.log_filter {
            base.log_filter = v;
        }
        if let Some(v) = patch.console_collapsed_default {
            base.console_collapsed_default = v;
        }
        if let Some(v) = patch.recent_files_limit {
            base.recent_files_limit = v;
        }
        if let Some(v) = patch.contrast {
            base.contrast = v;
        }
        if let Some(v) = patch.motion {
            base.motion = v;
        }
        if let Some(v) = patch.controller {
            base.controller = v;
        }
        if let Some(v) = &patch.protontricks_path {
            base.protontricks_path = v.clone();
        }
        if let Some(v) = patch.auto_install_prefix_deps {
            base.auto_install_prefix_deps = v;
        }
        if let Some(v) = &patch.profiles_directory {
            base.profiles_directory = v.clone();
        }
        if let Some(v) = patch.config_history_max {
            base.config_history_max = v;
        }
    }

    fn section_patch(&mut self, section: SettingsSection) -> Option<SettingsPatch> {
        let mut eff = self.snapshot.clone();
        if let Some(patch) = self.inflight.get(&section) {
            Self::apply_inflight(&mut eff, patch);
        }
        let base = &eff;
        let draft = &self.draft;
        let mut patch = SettingsPatch::default();
        match section {
            SettingsSection::General => {
                if draft.auto_load_last_profile != base.auto_load_last_profile {
                    patch.auto_load_last_profile = Some(draft.auto_load_last_profile);
                }
                if draft.default_proton_path.trim() != base.default_proton_path.trim() {
                    patch.default_proton_path = Some(draft.default_proton_path.trim().to_owned());
                }
                if draft.default_launch_method != base.default_launch_method {
                    patch.default_launch_method = Some(draft.default_launch_method.clone());
                }
                if draft.default_bundled_preset_id.trim() != base.default_bundled_preset_id.trim() {
                    patch.default_bundled_preset_id =
                        Some(draft.default_bundled_preset_id.trim().to_owned());
                }
                if draft.default_trainer_loading_mode != base.default_trainer_loading_mode {
                    patch.default_trainer_loading_mode =
                        Some(draft.default_trainer_loading_mode.clone());
                }
            }
            SettingsSection::Runner => {
                if draft.runner != base.runner {
                    patch.runner = Some(draft.runner);
                }
                if draft.umu_lookup_enabled != base.umu_lookup_enabled {
                    patch.umu_lookup_enabled = Some(draft.umu_lookup_enabled);
                }
            }
            SettingsSection::ProtonDefaults => {
                if draft.proton_provider.trim() != base.proton_provider.trim() {
                    patch.proton_provider = Some(draft.proton_provider.trim().to_owned());
                }
                if draft.proton_install_root.trim() != base.proton_install_root.trim() {
                    patch.proton_install_root = Some(draft.proton_install_root.trim().to_owned());
                }
                if draft.proton_include_prereleases != base.proton_include_prereleases {
                    patch.proton_include_prereleases = Some(draft.proton_include_prereleases);
                }
                if draft.proton_auto_suggest != base.proton_auto_suggest {
                    patch.proton_auto_suggest = Some(draft.proton_auto_suggest);
                }
                if draft.proton_binary_path.trim() != base.proton_binary_path.trim() {
                    patch.proton_binary_path = Some(draft.proton_binary_path.trim().to_owned());
                }
            }
            SettingsSection::Appearance => {
                match parse_scale(&draft.ui_scale_text) {
                    Some(scale) if (scale - base.ui_scale).abs() > f64::EPSILON => {
                        patch.ui_scale = Some(scale);
                    }
                    Some(_) => {}
                    None => {
                        self.field_errors.insert("ui_scale", PAGE_SCALE_MESSAGE);
                        return None;
                    }
                }
                if draft.density != base.density {
                    patch.density = Some(draft.density);
                }
                if draft.renderer != base.renderer.persisted {
                    patch.renderer = Some(draft.renderer);
                }
                if draft.log_filter != base.log_filter {
                    patch.log_filter = Some(draft.log_filter);
                }
                if draft.console_expanded_default == base.console_collapsed_default {
                    patch.console_collapsed_default = Some(!draft.console_expanded_default);
                }
                match parse_recent_limit(&draft.recent_files_limit_text) {
                    Some(limit) if limit != base.recent_files_limit => {
                        patch.recent_files_limit = Some(limit);
                    }
                    Some(_) => {}
                    None => {
                        self.field_errors
                            .insert("recent_files_limit", PAGE_RECENT_LIMIT_MESSAGE);
                        return None;
                    }
                }
            }
            SettingsSection::Accessibility => {
                if draft.contrast != base.contrast {
                    patch.contrast = Some(draft.contrast);
                }
                if draft.motion != base.motion {
                    patch.motion = Some(draft.motion);
                }
                if draft.controller != base.controller {
                    patch.controller = Some(draft.controller);
                }
            }
            SettingsSection::PrefixDeps => {
                if draft.protontricks_path.trim() != base.protontricks_path.trim() {
                    patch.protontricks_path = Some(draft.protontricks_path.trim().to_owned());
                }
                if draft.auto_install_prefix_deps != base.auto_install_prefix_deps {
                    patch.auto_install_prefix_deps = Some(draft.auto_install_prefix_deps);
                }
            }
            SettingsSection::Profiles => {
                if draft.profiles_directory.trim() != base.profiles_directory.trim() {
                    patch.profiles_directory = Some(draft.profiles_directory.trim().to_owned());
                }
                match parse_history_limit(&draft.config_history_text) {
                    Some(limit) if limit != base.config_history_max => {
                        patch.config_history_max = Some(limit);
                    }
                    Some(_) => {}
                    None => {
                        self.field_errors
                            .insert("config_history_max_revisions", PAGE_HISTORY_LIMIT_MESSAGE);
                        return None;
                    }
                }
            }
            SettingsSection::SteamGridDb
            | SettingsSection::Advanced
            | SettingsSection::ManageLaunchers
            | SettingsSection::StorageHealth
            | SettingsSection::DiagnosticExport => return None,
        }
        if patch.is_empty() {
            None
        } else {
            Some(patch)
        }
    }

    /// Merges `newer` into `patch`; fields set in `newer` win.
    fn merge_into(patch: &mut SettingsPatch, newer: &SettingsPatch) {
        macro_rules! take {
            ($field:ident) => {
                if newer.$field.is_some() {
                    patch.$field = newer.$field.clone();
                }
            };
        }
        take!(auto_load_last_profile);
        take!(default_proton_path);
        take!(default_launch_method);
        take!(default_bundled_preset_id);
        take!(default_trainer_loading_mode);
        take!(runner);
        take!(umu_lookup_enabled);
        take!(proton_provider);
        take!(proton_install_root);
        take!(proton_include_prereleases);
        take!(proton_auto_suggest);
        take!(proton_binary_path);
        take!(ui_scale);
        take!(density);
        take!(renderer);
        take!(log_filter);
        take!(console_collapsed_default);
        take!(recent_files_limit);
        take!(contrast);
        take!(motion);
        take!(controller);
        take!(protontricks_path);
        take!(auto_install_prefix_deps);
        take!(profiles_directory);
        take!(config_history_max);
    }

    /// Emits the save for `section` when it has a valid, non-empty patch.
    fn save_section(&mut self, section: SettingsSection) -> Vec<PageEffect> {
        let Some(patch) = self.section_patch(section) else {
            // Pristine (edited back to baseline) clears any stale
            // Saving/Failed chip; with a save still in flight its
            // outcome decides the next state.
            if !self.pending.contains_key(&section) {
                self.saves.insert(section, SectionSave::Idle);
            }
            return Vec::new();
        };
        self.save_seq += 1;
        let id = SaveId(self.save_seq);
        self.pending.insert(section, id);
        match self.inflight.get_mut(&section) {
            Some(existing) => Self::merge_into(existing, &patch),
            None => {
                self.inflight.insert(section, patch.clone());
            }
        }
        self.saves.insert(section, SectionSave::Saving);
        vec![PageEffect::SaveSection {
            section,
            id,
            patch: Box::new(patch),
        }]
    }

    fn apply_edit(&mut self, edit: &SettingsEdit) {
        match edit {
            SettingsEdit::AutoLoad(v) => self.draft.auto_load_last_profile = *v,
            SettingsEdit::DefaultProtonPath(v) => self.draft.default_proton_path = v.clone(),
            SettingsEdit::DefaultLaunchMethod(v) => self.draft.default_launch_method = v.clone(),
            SettingsEdit::DefaultBundledPreset(v) => {
                self.draft.default_bundled_preset_id = v.clone();
            }
            SettingsEdit::DefaultTrainerMode(v) => {
                self.draft.default_trainer_loading_mode = v.clone();
            }
            SettingsEdit::Runner(v) => self.draft.runner = *v,
            SettingsEdit::UmuLookup(v) => self.draft.umu_lookup_enabled = *v,
            SettingsEdit::ProtonProvider(v) => self.draft.proton_provider = v.clone(),
            SettingsEdit::ProtonInstallRoot(v) => self.draft.proton_install_root = v.clone(),
            SettingsEdit::ProtonPrereleases(v) => self.draft.proton_include_prereleases = *v,
            SettingsEdit::ProtonAutoSuggest(v) => self.draft.proton_auto_suggest = *v,
            SettingsEdit::ProtonBinaryPath(v) => self.draft.proton_binary_path = v.clone(),
            SettingsEdit::UiScale(v) => self.draft.ui_scale_text = v.clone(),
            SettingsEdit::Density(v) => self.draft.density = *v,
            SettingsEdit::Renderer(v) => self.draft.renderer = *v,
            SettingsEdit::LogFilter(v) => self.draft.log_filter = *v,
            SettingsEdit::ConsoleExpanded(v) => self.draft.console_expanded_default = *v,
            SettingsEdit::RecentLimit(v) => self.draft.recent_files_limit_text = v.clone(),
            SettingsEdit::Contrast(v) => self.draft.contrast = *v,
            SettingsEdit::Motion(v) => self.draft.motion = *v,
            SettingsEdit::Controller(v) => self.draft.controller = *v,
            SettingsEdit::ProtontricksPath(v) => self.draft.protontricks_path = v.clone(),
            SettingsEdit::AutoInstallDeps(v) => self.draft.auto_install_prefix_deps = *v,
            SettingsEdit::ProfilesDirectory(v) => self.draft.profiles_directory = v.clone(),
            SettingsEdit::ConfigHistory(v) => self.draft.config_history_text = v.clone(),
            SettingsEdit::SteamKey(v) => {
                self.draft.steamgriddb_key = v.clone();
                self.steam_key_notice = None;
                self.steam_key_error = None;
            }
        }
    }

    /// Field id whose validation error `edit` clears while typing.
    fn edit_field_id(edit: &SettingsEdit) -> Option<&'static str> {
        match edit {
            SettingsEdit::UiScale(_) => Some("ui_scale"),
            SettingsEdit::RecentLimit(_) => Some("recent_files_limit"),
            SettingsEdit::ConfigHistory(_) => Some("config_history_max_revisions"),
            _ => None,
        }
    }
}

impl ViewModel for SettingsPageModel {
    type Intent = PageIntent;
    type Effect = PageEffect;

    fn reduce(&mut self, intent: PageIntent) -> Vec<PageEffect> {
        match intent {
            PageIntent::Loaded(snapshot) => {
                // Keep in-flight sections Saving: their SaveFinished carries
                // its own snapshot and will reset baselines when it lands.
                let pending = self.pending.clone();
                // Controls are editable before a slow first load lands:
                // fields the user already changed keep their typed value
                // instead of snapping back to the loaded one (Codex P2).
                let mut draft = SettingsDraft::from_snapshot(&snapshot);
                let defaults = SettingsDraft::from_snapshot(&SettingsSnapshot::default());
                Self::overlay_user_edits(&mut draft, &self.draft, &defaults);
                draft.steamgriddb_key = self.draft.steamgriddb_key.clone();
                self.draft = draft;
                self.snapshot = snapshot;
                self.loaded = true;
                self.load_error = None;
                self.inflight
                    .retain(|section, _| pending.contains_key(section));
                for section in SettingsSection::ALL.iter().copied() {
                    if !pending.contains_key(&section) {
                        self.saves.insert(section, SectionSave::Idle);
                    }
                }
                Vec::new()
            }
            PageIntent::LoadFailed(error) => {
                self.loaded = true;
                if error.kind != crate::error::ServiceErrorKind::Cancelled {
                    self.load_error = Some(error.message);
                }
                Vec::new()
            }
            PageIntent::SelectSection(section) | PageIntent::RestoreSection(section) => {
                self.section = section;
                Vec::new()
            }
            PageIntent::Edit(edit) => {
                let section = edit.section();
                if let Some(field) = Self::edit_field_id(&edit) {
                    self.field_errors.remove(field);
                }
                self.apply_edit(&edit);
                if section == SettingsSection::SteamGridDb {
                    return Vec::new();
                }
                // Editing back to the baseline makes the section pristine.
                self.save_section(section)
            }
            PageIntent::SaveSteamKey => {
                let key = self.draft.steamgriddb_key.expose().trim().to_owned();
                if key.is_empty() {
                    return Vec::new();
                }
                self.steam_key_error = None;
                self.steam_key_notice = None;
                vec![PageEffect::SaveSteamKey {
                    key: Some(Secret::new(key)),
                }]
            }
            PageIntent::ClearSteamKey => {
                self.steam_key_error = None;
                self.steam_key_notice = None;
                vec![PageEffect::SaveSteamKey { key: None }]
            }
            PageIntent::SteamKeyFinished(result) => {
                match result {
                    Ok(has_key) => {
                        self.snapshot.has_steamgriddb_key = has_key;
                        self.draft.steamgriddb_key = Secret::default();
                        self.steam_key_error = None;
                        self.steam_key_notice = Some(if has_key {
                            "API key saved."
                        } else {
                            "API key cleared."
                        });
                    }
                    Err(error) => {
                        if error.kind != crate::error::ServiceErrorKind::Cancelled {
                            self.steam_key_error = Some(error.message);
                        }
                    }
                }
                Vec::new()
            }
            PageIntent::ClearRecentFiles => vec![PageEffect::ClearRecentFiles],
            PageIntent::RecentCleared(result) => {
                match result {
                    Ok(()) => {
                        self.snapshot.recent_files = Default::default();
                        self.notice = Some("Recent file history cleared.".to_owned());
                    }
                    Err(error) => {
                        if error.kind != crate::error::ServiceErrorKind::Cancelled {
                            self.notice = Some(error.message);
                        }
                    }
                }
                Vec::new()
            }
            PageIntent::ResetLayout => vec![PageEffect::ResetLayout],
            PageIntent::LayoutReset(result) => {
                match result {
                    Ok(()) => {
                        self.notice =
                            Some("Layout preferences cleared. Restart CrossHook to apply them everywhere.".to_owned());
                    }
                    Err(error) => {
                        if error.kind != crate::error::ServiceErrorKind::Cancelled {
                            self.notice = Some(error.message);
                        }
                    }
                }
                Vec::new()
            }
            PageIntent::SaveFinished {
                section,
                id,
                result,
            } => {
                if self.pending.get(&section) != Some(&id) {
                    // A newer save superseded this one. Its success is
                    // covered by the newer write, but its failure must
                    // not lose the fields only it carried: re-emit every
                    // still-unconfirmed field (Codex P2).
                    if result.is_err() {
                        if let Some(patch) = self.inflight.get(&section).cloned() {
                            if !patch.is_empty() {
                                self.save_seq += 1;
                                let new_id = SaveId(self.save_seq);
                                self.pending.insert(section, new_id);
                                self.saves.insert(section, SectionSave::Saving);
                                return vec![PageEffect::SaveSection {
                                    section,
                                    id: new_id,
                                    patch: Box::new(patch),
                                }];
                            }
                        }
                    }
                    return Vec::new();
                }
                self.pending.remove(&section);
                self.inflight.remove(&section);
                match result {
                    Ok(snapshot) => {
                        // Merge only this section's baseline from the reload:
                        // other sections may hold unsaved drafts.
                        self.merge_section_baseline(section, &snapshot);
                        self.snapshot.recent_files = snapshot.recent_files;
                        self.snapshot.renderer = snapshot.renderer;
                        self.snapshot.resolved_profiles_directory =
                            snapshot.resolved_profiles_directory;
                        self.snapshot.active_profiles_directory =
                            snapshot.active_profiles_directory;
                        self.snapshot.profiles_requires_restart =
                            snapshot.profiles_requires_restart;
                        self.snapshot.has_steamgriddb_key = snapshot.has_steamgriddb_key;
                        self.saves.insert(section, SectionSave::Saved);
                    }
                    Err(error) => {
                        if error.kind == crate::error::ServiceErrorKind::Cancelled {
                            self.saves.insert(section, SectionSave::Idle);
                        } else {
                            self.saves
                                .insert(section, SectionSave::Failed(error.message));
                        }
                    }
                }
                Vec::new()
            }
            PageIntent::RetrySave(section) => self.save_section(section),
            PageIntent::BrowseProfilesDirectory => vec![PageEffect::PickProfilesDirectory],
            PageIntent::BrowseProtontricksBinary => vec![PageEffect::PickProtontricksBinary],
            PageIntent::ProfilesDirectoryPicked(path) => {
                self.reduce(PageIntent::Edit(SettingsEdit::ProfilesDirectory(path)))
            }
            PageIntent::ProtontricksPicked(path) => {
                self.reduce(PageIntent::Edit(SettingsEdit::ProtontricksPath(path)))
            }
            PageIntent::OpenSteamGridDbPage => vec![PageEffect::OpenKeyPage],
            PageIntent::RestartApp => vec![PageEffect::Restart],
        }
    }
}

impl SettingsPageModel {
    /// Copies every field the user changed before the first load
    /// (`current` differs from the pre-load `defaults`) into `draft`.
    fn overlay_user_edits(
        draft: &mut SettingsDraft,
        current: &SettingsDraft,
        defaults: &SettingsDraft,
    ) {
        macro_rules! keep {
            ($field:ident) => {
                if current.$field != defaults.$field {
                    draft.$field = current.$field.clone();
                }
            };
        }
        keep!(auto_load_last_profile);
        keep!(default_proton_path);
        keep!(default_launch_method);
        keep!(default_bundled_preset_id);
        keep!(default_trainer_loading_mode);
        keep!(runner);
        keep!(umu_lookup_enabled);
        keep!(proton_provider);
        keep!(proton_install_root);
        keep!(proton_include_prereleases);
        keep!(proton_auto_suggest);
        keep!(proton_binary_path);
        keep!(ui_scale_text);
        keep!(density);
        keep!(renderer);
        keep!(log_filter);
        keep!(console_expanded_default);
        keep!(recent_files_limit_text);
        keep!(contrast);
        keep!(motion);
        keep!(controller);
        keep!(protontricks_path);
        keep!(auto_install_prefix_deps);
        keep!(profiles_directory);
        keep!(config_history_text);
    }

    /// Copies `section`'s saved values from a reload into the baseline,
    /// without touching other sections' drafts or baselines.
    fn merge_section_baseline(&mut self, section: SettingsSection, saved: &SettingsSnapshot) {
        let base = &mut self.snapshot;
        match section {
            SettingsSection::General => {
                base.auto_load_last_profile = saved.auto_load_last_profile;
                base.last_used_profile = saved.last_used_profile.clone();
                base.default_proton_path = saved.default_proton_path.clone();
                base.default_launch_method = saved.default_launch_method.clone();
                base.default_bundled_preset_id = saved.default_bundled_preset_id.clone();
                base.default_trainer_loading_mode = saved.default_trainer_loading_mode.clone();
            }
            SettingsSection::Runner => {
                base.runner = saved.runner;
                base.umu_lookup_enabled = saved.umu_lookup_enabled;
                base.steam_client_path = saved.steam_client_path.clone();
            }
            SettingsSection::ProtonDefaults => {
                base.proton_provider = saved.proton_provider.clone();
                base.proton_install_root = saved.proton_install_root.clone();
                base.proton_include_prereleases = saved.proton_include_prereleases;
                base.proton_auto_suggest = saved.proton_auto_suggest;
                base.proton_binary_path = saved.proton_binary_path.clone();
            }
            SettingsSection::Appearance => {
                base.ui_scale = saved.ui_scale;
                base.density = saved.density;
                base.log_filter = saved.log_filter;
                base.console_collapsed_default = saved.console_collapsed_default;
                base.recent_files_limit = saved.recent_files_limit;
            }
            SettingsSection::Accessibility => {
                base.contrast = saved.contrast;
                base.motion = saved.motion;
                base.controller = saved.controller;
            }
            SettingsSection::PrefixDeps => {
                base.protontricks_path = saved.protontricks_path.clone();
                base.auto_install_prefix_deps = saved.auto_install_prefix_deps;
            }
            SettingsSection::Profiles => {
                base.profiles_directory = saved.profiles_directory.clone();
                base.config_history_max = saved.config_history_max;
            }
            SettingsSection::SteamGridDb
            | SettingsSection::Advanced
            | SettingsSection::ManageLaunchers
            | SettingsSection::StorageHealth
            | SettingsSection::DiagnosticExport => {}
        }
        // Renderer persisted value is an Appearance baseline too, but the
        // effective/source pair is refreshed separately in SaveFinished.
        if section == SettingsSection::Appearance {
            base.renderer.persisted = saved.renderer.persisted;
        }
    }
}

#[cfg(test)]
mod tests;
