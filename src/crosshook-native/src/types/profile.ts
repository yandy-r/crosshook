import type { LaunchHook } from './generated/launch_hooks';
import type { LaunchCommandArguments } from './launch-command-arguments';
import { DEFAULT_LAUNCH_COMMAND_ARGUMENTS } from './launch-command-arguments';
import type { LaunchOptimizations } from './launch-optimizations';
import type { UmuPreference } from './settings';

export type { HookStage, LaunchHook } from './generated/launch_hooks';

export type LaunchMethod = '' | 'steam_applaunch' | 'proton_run' | 'native';

export type GamescopeFilter = 'fsr' | 'nis' | 'linear' | 'nearest' | 'pixel';

export interface GamescopeConfig {
  enabled: boolean;
  internal_width?: number;
  internal_height?: number;
  output_width?: number;
  output_height?: number;
  frame_rate_limit?: number;
  fsr_sharpness?: number;
  upscale_filter?: GamescopeFilter;
  fullscreen: boolean;
  borderless: boolean;
  grab_cursor: boolean;
  force_grab_cursor: boolean;
  hdr_enabled: boolean;
  allow_nested: boolean;
  extra_args: string[];
}

export const DEFAULT_GAMESCOPE_CONFIG: GamescopeConfig = {
  enabled: false,
  fullscreen: false,
  borderless: false,
  grab_cursor: false,
  force_grab_cursor: false,
  hdr_enabled: false,
  allow_nested: false,
  extra_args: [],
};

export type MangoHudPosition =
  | 'top-left'
  | 'top-right'
  | 'bottom-left'
  | 'bottom-right'
  | 'top-center'
  | 'bottom-center';

export interface MangoHudConfig {
  enabled: boolean;
  fps_limit?: number;
  gpu_stats: boolean;
  cpu_stats: boolean;
  ram: boolean;
  frametime: boolean;
  battery: boolean;
  watt: boolean;
  position?: MangoHudPosition;
}

export const DEFAULT_MANGOHUD_CONFIG: MangoHudConfig = {
  enabled: false,
  gpu_stats: false,
  cpu_stats: false,
  ram: false,
  frametime: false,
  battery: false,
  watt: false,
};

/** IPC DTO from `profile_list_bundled_optimization_presets`. */
export interface BundledOptimizationPreset {
  preset_id: string;
  display_name: string;
  vendor: string;
  mode: string;
  enabled_option_ids: string[];
  catalog_version: number;
}
export type TrainerLoadingMode = 'source_directory' | 'copy_to_prefix';

export type InjectionMethod = 'disabled' | 'load_library' | 'manual_map';
export type InjectionStage = 'trainer_launch' | 'game_process_ready' | 'manual';
export type InjectionFallback = 'warn_and_continue' | 'disable_hook' | 'abort_launch';

export interface LoadedDllHook {
  id: string;
  name: string;
  path: string;
  enabled: boolean;
}

export interface InjectionSection {
  /** Legacy mirror retained for older profile consumers. Prefer `loaded_hooks`. */
  dll_paths: string[];
  /** Legacy mirror retained for older profile consumers. Prefer `loaded_hooks.enabled`. */
  inject_on_launch: boolean[];
  loaded_hooks: LoadedDllHook[];
  method: InjectionMethod;
  stage: InjectionStage;
  timeout_ms: number;
  fallback: InjectionFallback;
}

export const DEFAULT_INJECTION_SECTION: InjectionSection = {
  dll_paths: [],
  inject_on_launch: [],
  loaded_hooks: [],
  method: 'disabled',
  stage: 'trainer_launch',
  timeout_ms: 0,
  fallback: 'warn_and_continue',
};

export interface GameProfile {
  game: {
    name: string;
    executable_path: string;
    custom_cover_art_path?: string;
    custom_portrait_art_path?: string;
    custom_background_art_path?: string;
  };
  trainer: {
    path: string;
    type: string;
    /** Catalog id (`standalone`, `aurora`, …); omitted in TOML when `unknown`. */
    trainer_type?: string;
    loading_mode: TrainerLoadingMode;
    /** Winetricks/protontricks verbs required by this trainer. */
    required_protontricks?: string[];
    /** Optional digest from community profile manifest (advisory at launch). */
    community_trainer_sha256?: string;
  };
  injection: InjectionSection;
  steam: {
    enabled: boolean;
    app_id: string;
    compatdata_path: string;
    proton_path: string;
    launcher: {
      icon_path: string;
      display_name: string;
    };
  };
  runtime: {
    prefix_path: string;
    proton_path: string;
    working_directory: string;
    steam_app_id?: string;
    umu_game_id?: string;
    umu_store?: string;
    umu_codename?: string;
    /**
     * Per-profile umu preference override. `undefined` inherits the global
     * `AppSettingsData.umu_preference`; otherwise overrides it for this profile only.
     */
    umu_preference?: UmuPreference;
  };
  launch: {
    method: LaunchMethod;
    optimizations: LaunchOptimizations;
    /** Curated command-argument IDs and custom argv tokens for supported launch methods. */
    command_arguments: LaunchCommandArguments;
    /** Named optimization bundles (`[launch.presets.<name>]` in profile TOML). */
    presets?: Record<string, LaunchOptimizations>;
    /** When set and present in `presets`, optimizations are kept in sync with that entry. */
    active_preset?: string;
    custom_env_vars: Record<string, string>;
    /** When true, trainer processes are launched in an isolated network namespace via `unshare --net`. */
    network_isolation?: boolean;
    gamescope?: GamescopeConfig;
    trainer_gamescope?: GamescopeConfig;
    mangohud?: MangoHudConfig;
  };
  local_override?: {
    game: {
      executable_path: string;
      custom_cover_art_path?: string;
      custom_portrait_art_path?: string;
      custom_background_art_path?: string;
    };
    trainer: {
      path: string;
      extra_protontricks?: string[];
    };
    steam: {
      compatdata_path: string;
      proton_path: string;
    };
    runtime: {
      prefix_path: string;
      proton_path: string;
    };
  };
  /** Scripts to run before the game process is started. */
  pre_launch_hooks?: LaunchHook[];
  /** Scripts to run after the game process exits. */
  post_exit_hooks?: LaunchHook[];
}

interface SerializedLocalOverrideSection {
  game?: Partial<NonNullable<GameProfile['local_override']>['game']>;
  trainer?: Partial<NonNullable<GameProfile['local_override']>['trainer']>;
  steam?: Partial<NonNullable<GameProfile['local_override']>['steam']>;
  runtime?: Partial<NonNullable<GameProfile['local_override']>['runtime']>;
}

interface SerializedInjectionSection extends Partial<Omit<InjectionSection, 'loaded_hooks'>> {
  loaded_hooks?: Array<Partial<LoadedDllHook>>;
}

export interface SerializedGameProfile extends Omit<GameProfile, 'runtime' | 'local_override' | 'injection'> {
  injection?: SerializedInjectionSection;
  runtime?: Partial<GameProfile['runtime']>;
  local_override?: SerializedLocalOverrideSection;
}

const DEFAULT_RUNTIME_SECTION: GameProfile['runtime'] = {
  prefix_path: '',
  proton_path: '',
  working_directory: '',
  steam_app_id: '',
  umu_game_id: '',
  umu_store: '',
  umu_codename: '',
};

const DEFAULT_LOCAL_OVERRIDE_SECTION: NonNullable<GameProfile['local_override']> = {
  game: {
    executable_path: '',
    custom_cover_art_path: '',
    custom_portrait_art_path: '',
    custom_background_art_path: '',
  },
  trainer: {
    path: '',
    extra_protontricks: [],
  },
  steam: {
    compatdata_path: '',
    proton_path: '',
  },
  runtime: {
    prefix_path: '',
    proton_path: '',
  },
};

const DEFAULT_LAUNCH_SECTION: GameProfile['launch'] = {
  method: '',
  optimizations: {
    enabled_option_ids: [],
  },
  command_arguments: { ...DEFAULT_LAUNCH_COMMAND_ARGUMENTS },
  presets: {},
  active_preset: '',
  custom_env_vars: {},
  network_isolation: true,
};

function loadedDllHookNameFromPath(path: string, index: number): string {
  const basename = path.split(/[\\/]/).pop()?.trim() ?? '';
  return basename || `DLL hook ${index + 1}`;
}

function normalizeLoadedDllHook(hook: Partial<LoadedDllHook>, index: number): LoadedDllHook {
  const path = hook.path ?? '';
  return {
    id: hook.id?.trim() || `loaded-dll-hook-${index + 1}`,
    name: hook.name?.trim() || loadedDllHookNameFromPath(path, index),
    path,
    enabled: hook.enabled ?? false,
  };
}

function normalizeLegacyLoadedDllHooks(injection: SerializedInjectionSection | undefined): LoadedDllHook[] {
  const dllPaths = injection?.dll_paths ?? [];
  const injectOnLaunch = injection?.inject_on_launch ?? [];
  return dllPaths.map((path, index) =>
    normalizeLoadedDllHook(
      {
        id: `legacy-dll-hook-${index + 1}`,
        name: loadedDllHookNameFromPath(path, index),
        path,
        enabled: injectOnLaunch[index] ?? false,
      },
      index
    )
  );
}

export function normalizeInjectionSection(injection: SerializedInjectionSection | undefined): InjectionSection {
  const hasCanonicalLoadedHooks = injection?.loaded_hooks !== undefined;
  const loaded_hooks = hasCanonicalLoadedHooks
    ? (injection.loaded_hooks?.map((hook, index) => normalizeLoadedDllHook(hook, index)) ?? [])
    : normalizeLegacyLoadedDllHooks(injection);

  return {
    ...DEFAULT_INJECTION_SECTION,
    ...(injection ?? {}),
    loaded_hooks,
    dll_paths: loaded_hooks.map((hook) => hook.path),
    inject_on_launch: loaded_hooks.map((hook) => hook.enabled),
  };
}

export function normalizeSerializedGameProfile(profile: SerializedGameProfile): GameProfile {
  const injection = normalizeInjectionSection(profile.injection);

  return {
    ...profile,
    game: {
      ...profile.game,
      custom_cover_art_path: profile.game.custom_cover_art_path ?? '',
      custom_portrait_art_path: profile.game.custom_portrait_art_path ?? '',
      custom_background_art_path: profile.game.custom_background_art_path ?? '',
    },
    trainer: {
      ...profile.trainer,
      trainer_type: profile.trainer.trainer_type ?? 'unknown',
      required_protontricks: [...(profile.trainer.required_protontricks ?? [])],
      community_trainer_sha256: profile.trainer.community_trainer_sha256 ?? '',
    },
    injection,
    steam: {
      ...profile.steam,
      launcher: {
        icon_path: profile.steam.launcher?.icon_path ?? '',
        display_name: profile.steam.launcher?.display_name ?? '',
      },
    },
    runtime: {
      ...DEFAULT_RUNTIME_SECTION,
      ...(profile.runtime ?? {}),
    },
    launch: {
      ...DEFAULT_LAUNCH_SECTION,
      ...profile.launch,
      optimizations: {
        enabled_option_ids: [...(profile.launch.optimizations?.enabled_option_ids ?? [])],
      },
      command_arguments: {
        enabled_argument_ids: [...(profile.launch.command_arguments?.enabled_argument_ids ?? [])],
        custom_args: [...(profile.launch.command_arguments?.custom_args ?? [])],
      },
      presets: { ...(profile.launch.presets ?? {}) },
      custom_env_vars: { ...(profile.launch.custom_env_vars ?? {}) },
    },
    local_override: {
      game: {
        ...DEFAULT_LOCAL_OVERRIDE_SECTION.game,
        ...(profile.local_override?.game ?? {}),
      },
      trainer: {
        ...DEFAULT_LOCAL_OVERRIDE_SECTION.trainer,
        ...(profile.local_override?.trainer ?? {}),
        extra_protontricks: [...(profile.local_override?.trainer?.extra_protontricks ?? [])],
      },
      steam: {
        ...DEFAULT_LOCAL_OVERRIDE_SECTION.steam,
        ...(profile.local_override?.steam ?? {}),
      },
      runtime: {
        ...DEFAULT_LOCAL_OVERRIDE_SECTION.runtime,
        ...(profile.local_override?.runtime ?? {}),
      },
    },
    pre_launch_hooks: [...(profile.pre_launch_hooks ?? [])],
    post_exit_hooks: [...(profile.post_exit_hooks ?? [])],
  };
}

/** Empty profile for install / wizard drafts; matches normalized editor shape. */
export function createDefaultProfile(): GameProfile {
  return normalizeSerializedGameProfile({
    game: { name: '', executable_path: '' },
    trainer: {
      path: '',
      type: '',
      loading_mode: 'source_directory',
    },
    injection: DEFAULT_INJECTION_SECTION,
    steam: {
      enabled: false,
      app_id: '',
      compatdata_path: '',
      proton_path: '',
      launcher: { icon_path: '', display_name: '' },
    },
    launch: {
      method: 'proton_run',
      optimizations: { enabled_option_ids: [] },
      command_arguments: { enabled_argument_ids: [], custom_args: [] },
      custom_env_vars: {},
    },
  });
}

/**
 * IPC result from the `profile_duplicate` Tauri command.
 *
 * Mirrors the Rust `DuplicateProfileResult` struct in
 * `crosshook-core/src/profile/toml_store.rs`. Both sides must stay in sync --
 * field names use snake_case to match serde serialization.
 */
export interface DuplicateProfileResult {
  /** Generated unique name for the duplicate (e.g. "MyGame (Copy)", "MyGame (Copy 2)"). */
  name: string;
  /** Full clone of the source profile's data. */
  profile: GameProfile;
}

export interface SerializedDuplicateProfileResult extends Omit<DuplicateProfileResult, 'profile'> {
  profile: SerializedGameProfile;
}

/**
 * Collection-scoped overrides for the editable subset of `LaunchSection`.
 *
 * Mirrors the Rust `CollectionDefaultsSection` struct in
 * `crates/crosshook-core/src/profile/models.rs`. The field set matches what the
 * inline editor inside `<CollectionViewModal>` exposes; profile-level
 * `presets` / `active_preset` are edited from Library Hero Detail.
 *
 * Semantics:
 * - `undefined` (or absent) for any optional field means "inherit from the
 *   profile's base value" — the merge layer leaves it untouched.
 * - `custom_env_vars` is an **additive merge**: collection entries union with
 *   the profile's `launch.custom_env_vars` and the collection key wins on
 *   collision.
 *
 * Tauri serializes Rust `Option<T>` to `undefined`/missing JSON fields, so use
 * `?` (optional) here, never `| null`.
 */
export interface CollectionDefaults {
  method?: LaunchMethod;
  optimizations?: LaunchOptimizations;
  custom_env_vars?: Record<string, string>;
  network_isolation?: boolean;
  gamescope?: GamescopeConfig;
  trainer_gamescope?: GamescopeConfig;
  mangohud?: MangoHudConfig;
}

/** Returns true when no field of `d` would influence the merge layer. */
export function isCollectionDefaultsEmpty(d: CollectionDefaults | null | undefined): boolean {
  if (!d) return true;
  const methodUnset = d.method === undefined || (typeof d.method === 'string' && d.method.trim() === '');
  return (
    methodUnset &&
    d.optimizations === undefined &&
    (d.custom_env_vars === undefined || Object.keys(d.custom_env_vars).length === 0) &&
    d.network_isolation === undefined &&
    d.gamescope === undefined &&
    d.trainer_gamescope === undefined &&
    d.mangohud === undefined
  );
}

/**
 * Result of `profile_save_environment` (Classic's Environment blur autosave).
 * `conflict` means the stored Environment record no longer matched the one the
 * editor last saw, so nothing was written; `custom_env_vars` is the stored record.
 */
export type EnvironmentSaveResult =
  | { status: 'saved'; custom_env_vars: Record<string, string> }
  | { status: 'conflict'; custom_env_vars: Record<string, string> };
