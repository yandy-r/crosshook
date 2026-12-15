//! Patch construction for [`SettingsPageModel`]: diffing drafts
//! against baseline + in-flight values (extracted from `page_vm` to
//! keep each file near the ~500-line soft cap), and
//! [`SettingsPatch::merge`], shared with the bridge's settings writer.

use super::page::SettingsSection;
use super::page_model::{
    parse_history_limit, parse_recent_limit, parse_scale, SettingsPatch, SettingsSnapshot,
    PAGE_HISTORY_LIMIT_MESSAGE, PAGE_RECENT_LIMIT_MESSAGE, PAGE_SCALE_MESSAGE,
};
use super::page_vm::SettingsPageModel;

impl SettingsPageModel {
    pub(super) fn apply_inflight(base: &mut SettingsSnapshot, patch: &SettingsPatch) {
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

    pub(super) fn section_patch(&mut self, section: SettingsSection) -> Option<SettingsPatch> {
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
            }
            SettingsSection::Advanced => {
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
}

impl SettingsPatch {
    /// Merges `newer` into `self`; fields set in `newer` win. The view
    /// model folds a section's in-flight saves with it, and the bridge's
    /// settings writer folds queued saves, so both keep the same fields.
    pub fn merge(&mut self, newer: SettingsPatch) {
        macro_rules! take {
            ($field:ident) => {
                if newer.$field.is_some() {
                    self.$field = newer.$field;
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
}
