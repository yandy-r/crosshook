import type { ExternalTrainerSourceSubscription } from './discovery';
import type { LibraryViewMode } from './library';

export type { ExternalTrainerSourceSubscription } from './discovery';

/** Three-way umu launcher preference. Mirrors Rust `crosshook_core::settings::UmuPreference`. */
export type UmuPreference = 'auto' | 'umu' | 'proton';
export type UmuDatabaseLookupPreference = 'disabled' | 'enabled';

/** Mirrors Rust `crosshook_core::settings::HighContrastPreference`. Legacy bools normalize backend-side. */
export type HighContrastPreference = 'auto' | 'on' | 'off';
/** Mirrors Rust `crosshook_core::settings::ReducedMotionPreference`. */
export type ReducedMotionPreference = 'auto' | 'reduced' | 'full';

/** Mirrors Rust `crosshook_core::settings::UiDensity`. */
export type UiDensity = 'compact' | 'comfortable' | 'spacious';
/** Mirrors Rust `crosshook_core::settings::UiRenderer`. */
export type UiRenderer = 'auto' | 'vulkan' | 'gl' | 'lavapipe' | 'llvmpipe-gl';
/** Mirrors Rust `crosshook_core::settings::ControllerMode`. */
export type ControllerMode = 'auto' | 'on' | 'off';

/**
 * The `[ui]` settings table (layout and display preferences). Mirrors Rust
 * `crosshook_core::settings::UiSettings` as returned by `settings_load`
 * (unknown keys in `ui.extra` are never sent to the frontend). Optional keys
 * are absent when unset; `library_view_mode` reads as `'grid'` when absent.
 *
 * Classic never writes `[ui]` through `settings_save`; the only Classic write
 * path is the `settings_set_library_view_mode` command.
 */
export interface UiSettings {
  library_view_mode?: LibraryViewMode;
  window_width?: number;
  window_height?: number;
  ui_scale: number;
  density: UiDensity;
  renderer: UiRenderer;
  /** GPU PCI device id (`0x` + four lowercase hex digits); absent lets the native UI choose. */
  gpu_device?: string;
  controller_mode: ControllerMode;
  sidebar_collapsed: boolean;
  inspector_width: number;
  console_drawer_height: number;
  palette_recent: string[];
}

export const DEFAULT_UI_SETTINGS: UiSettings = {
  ui_scale: 1,
  density: 'comfortable',
  renderer: 'auto',
  controller_mode: 'auto',
  sidebar_collapsed: false,
  inspector_width: 320,
  console_drawer_height: 280,
  palette_recent: [],
};

export interface CommunityTapSubscription {
  url: string;
  branch?: string;
  pinned_commit?: string;
}

export interface ConfigHistorySettings {
  max_revisions: number;
}

/** Payload for `settings_save` (matches Rust `SettingsSaveRequest`). */
export interface SettingsSaveRequest {
  auto_load_last_profile: boolean;
  last_used_profile: string;
  community_taps: CommunityTapSubscription[];
  onboarding_completed: boolean;
  offline_mode: boolean;
  /** Tri-state high-contrast preference. */
  high_contrast?: HighContrastPreference;
  /** Tri-state reduced-motion preference (`auto` follows the OS media query). */
  reduced_motion?: ReducedMotionPreference;
  default_proton_path: string;
  default_launch_method: string;
  default_bundled_optimization_preset_id: string;
  default_trainer_loading_mode: string;
  log_filter: string;
  console_drawer_collapsed_default: boolean;
  recent_files_limit: number;
  profiles_directory: string;
  protontricks_binary_path: string;
  auto_install_prefix_deps: boolean;
  discovery_enabled: boolean;
  external_trainer_sources?: ExternalTrainerSourceSubscription[];
  /** When true, show ProtonUp runtime suggestions for community profiles. */
  protonup_auto_suggest?: boolean;
  /** Optional path override for the ProtonUp binary; empty = auto-detect. */
  protonup_binary_path?: string;
  /** Default provider id used by the native Proton manager; empty = first available. */
  protonup_default_provider?: string;
  /** Default install root path for the native Proton manager; empty = auto-pick writable root. */
  protonup_default_install_root?: string;
  /** When true, include pre-release versions in the native Proton manager catalog. */
  protonup_include_prereleases?: boolean;
  /** Non-Steam launch preference: `auto` (umu when available, else Proton; a Steam game in a Steam compatdata prefix on a Proton with protonfixes uses direct Proton), `umu` (always umu-run), `proton` (always direct Proton). */
  umu_preference: UmuPreference;
  /** Opt-in online `(store,codename) -> umu GAMEID` lookup. */
  umu_database_lookup: UmuDatabaseLookupPreference;
  /** Capability-level hint dismissals for the host-tool dashboard. */
  host_tool_dashboard_dismissed_hints?: string[];
  /** Optional default category filter for the host-tool dashboard. */
  host_tool_dashboard_default_category_filter?: string | null;
  /** RFC 3339 timestamp of when the user dismissed the umu install nag; `null` = not yet dismissed. */
  install_nag_dismissed_at?: string | null;
  /** RFC 3339 timestamp of when the user dismissed the Steam Deck caveats nag; `null` = not yet dismissed. */
  steam_deck_caveats_dismissed_at?: string | null;
  config_history?: ConfigHistorySettings;
}

export interface AppSettingsData extends SettingsSaveRequest {
  /** True when a SteamGridDB API key is stored on the backend. The raw key is never sent to the frontend. */
  has_steamgriddb_api_key: boolean;
  /** Resolved from settings (may differ from active until restart). */
  resolved_profiles_directory: string;
  active_profiles_directory: string;
  profiles_directory_requires_restart: boolean;
  /** Tri-state high-contrast preference. */
  high_contrast: HighContrastPreference;
  /** Tri-state reduced-motion preference (`auto` follows the OS media query). */
  reduced_motion: ReducedMotionPreference;
  /** `[ui]` table; returned by `settings_load` but never part of `SettingsSaveRequest`. */
  ui: UiSettings;
}

export function toSettingsSaveRequest(s: AppSettingsData): SettingsSaveRequest {
  const base: SettingsSaveRequest = {
    auto_load_last_profile: s.auto_load_last_profile,
    last_used_profile: s.last_used_profile,
    community_taps: s.community_taps,
    onboarding_completed: s.onboarding_completed,
    offline_mode: s.offline_mode,
    high_contrast: s.high_contrast,
    reduced_motion: s.reduced_motion,
    default_proton_path: s.default_proton_path,
    default_launch_method: s.default_launch_method,
    default_bundled_optimization_preset_id: s.default_bundled_optimization_preset_id,
    default_trainer_loading_mode: s.default_trainer_loading_mode,
    log_filter: s.log_filter,
    console_drawer_collapsed_default: s.console_drawer_collapsed_default,
    recent_files_limit: s.recent_files_limit,
    profiles_directory: s.profiles_directory,
    protontricks_binary_path: s.protontricks_binary_path,
    auto_install_prefix_deps: s.auto_install_prefix_deps,
    discovery_enabled: s.discovery_enabled,
    external_trainer_sources: s.external_trainer_sources,
    protonup_auto_suggest: s.protonup_auto_suggest,
    protonup_binary_path: s.protonup_binary_path,
    protonup_default_provider: s.protonup_default_provider,
    protonup_default_install_root: s.protonup_default_install_root,
    protonup_include_prereleases: s.protonup_include_prereleases,
    umu_preference: s.umu_preference,
    umu_database_lookup: s.umu_database_lookup,
    host_tool_dashboard_dismissed_hints: s.host_tool_dashboard_dismissed_hints,
    host_tool_dashboard_default_category_filter: s.host_tool_dashboard_default_category_filter,
    config_history: s.config_history,
  };
  // Do not set `install_nag_dismissed_at` when null/undefined so the key is absent
  // (not present on the object). Shallow merge in browser mocks and backend merge both
  // treat absent as preserve; only a concrete string should be sent for this field from
  // a full snapshot so stale null does not clobber via `{ ...prev, ...next }`.
  if (s.install_nag_dismissed_at != null) {
    base.install_nag_dismissed_at = s.install_nag_dismissed_at;
  }
  if (s.steam_deck_caveats_dismissed_at != null) {
    base.steam_deck_caveats_dismissed_at = s.steam_deck_caveats_dismissed_at;
  }
  return base;
}

export const DEFAULT_APP_SETTINGS: AppSettingsData = {
  auto_load_last_profile: false,
  last_used_profile: '',
  community_taps: [],
  onboarding_completed: false,
  offline_mode: false,
  high_contrast: 'auto',
  reduced_motion: 'auto',
  has_steamgriddb_api_key: false,
  default_proton_path: '',
  default_launch_method: '',
  default_bundled_optimization_preset_id: '',
  default_trainer_loading_mode: 'source_directory',
  log_filter: 'info',
  console_drawer_collapsed_default: true,
  recent_files_limit: 10,
  profiles_directory: '',
  resolved_profiles_directory: '',
  active_profiles_directory: '',
  profiles_directory_requires_restart: false,
  protontricks_binary_path: '',
  auto_install_prefix_deps: false,
  discovery_enabled: false,
  external_trainer_sources: [],
  protonup_auto_suggest: true,
  protonup_binary_path: '',
  protonup_default_provider: '',
  protonup_default_install_root: '',
  protonup_include_prereleases: false,
  umu_preference: 'auto',
  umu_database_lookup: 'disabled',
  host_tool_dashboard_dismissed_hints: [],
  host_tool_dashboard_default_category_filter: null,
  install_nag_dismissed_at: null,
  steam_deck_caveats_dismissed_at: null,
  config_history: { max_revisions: 20 },
  ui: { ...DEFAULT_UI_SETTINGS },
};

export interface RecentFilesData {
  game_paths: string[];
  trainer_paths: string[];
  dll_paths: string[];
}
