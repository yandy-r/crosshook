import { createDefaultProfile, type SerializedGameProfile } from '@/types/profile';
import { configuredLaunchMethod } from '@/utils/launch';

export interface LaunchSettingsEntry {
  label: string;
  value: string;
}

const DEFAULT_PROFILE = createDefaultProfile();
const DEFAULT_LAUNCH_SETTINGS = new Map(Object.entries(DEFAULT_PROFILE.launch));
const LAUNCH_SETTING_LABELS = new Map([
  ['command_arguments', 'Launch arguments'],
  ['optimizations', 'Launch optimizations'],
  ['presets', 'Launch presets'],
  ['active_preset', 'Active launch preset'],
  ['gamescope', 'Game Gamescope settings'],
  ['trainer_gamescope', 'Trainer Gamescope settings'],
  ['mangohud', 'MangoHud settings'],
  ['network_isolation', 'Trainer network isolation'],
]);

function changedValue(value: unknown, defaultValue: unknown): unknown {
  if (value === undefined || value === null || value === '' || value === defaultValue) return undefined;
  if (Array.isArray(value)) return value.length ? value : undefined;
  if (typeof value !== 'object') return value;

  const defaults = new Map(
    Object.entries(typeof defaultValue === 'object' && defaultValue !== null ? defaultValue : {})
  );
  const entries = Object.entries(value).flatMap(([key, entry]) => {
    const changed = changedValue(entry, defaults.get(key));
    return changed === undefined ? [] : [[key, changed]];
  });
  return entries.length ? Object.fromEntries(entries) : undefined;
}

function displayValue(value: unknown): string {
  // Quote strings so whitespace and empty values are visible. Escape format
  // controls as well so imported text cannot reorder the displayed settings.
  return JSON.stringify(value, null, 2).replace(
    /[\p{Cf}\u2028\u2029]/gu,
    (character) => `\\u{${character.codePointAt(0)?.toString(16)}}`
  );
}

/** Display the settings the wizard has not already shown. Direct imports review runner fields too. */
export function launchSettingsReview(
  profile: SerializedGameProfile,
  from: 'wizard' | 'catalog'
): LaunchSettingsEntry[] {
  const entries: LaunchSettingsEntry[] = [];
  function add(label: string, value: unknown, defaultValue?: unknown) {
    const changed = changedValue(value, defaultValue);
    if (changed !== undefined) entries.push({ label, value: displayValue(changed) });
  }

  const { launch, runtime, steam, trainer } = profile;
  const { custom_env_vars, method, ...launchSettings } = launch;
  for (const [name, value] of Object.entries(custom_env_vars ?? {})) {
    entries.push({ label: `Environment variable ${displayValue(name)}`, value: displayValue(value) });
  }
  for (const [key, value] of Object.entries(launchSettings)) {
    add(
      LAUNCH_SETTING_LABELS.get(key) ?? `Launch setting ${displayValue(key)}`,
      value,
      DEFAULT_LAUNCH_SETTINGS.get(key)
    );
  }
  add('Pre-launch hooks', profile.pre_launch_hooks);
  add('Post-exit hooks', profile.post_exit_hooks);
  add('DLL injection settings', profile.injection, DEFAULT_PROFILE.injection);
  add('Local overrides', profile.local_override);

  const { prefix_path, ...otherRuntime } = runtime ?? {};
  const { app_id, compatdata_path, proton_path, ...otherSteam } = steam;
  const { path, ...otherTrainer } = trainer;
  add('Runtime settings', otherRuntime, DEFAULT_PROFILE.runtime);
  add('Steam settings', otherSteam, DEFAULT_PROFILE.steam);
  add('Trainer settings', otherTrainer, DEFAULT_PROFILE.trainer);

  if (from === 'catalog') {
    add('Launch method', method);
    add('Game executable', profile.game.executable_path);
    add('Trainer path', path);
    add('Runtime prefix path', prefix_path);
    add('Steam App ID', app_id);
    add('Compatdata path', compatdata_path);
    add('Steam Proton path', proton_path);
  } else if (!configuredLaunchMethod(method)) {
    add('Launch method', method);
  }
  return entries;
}
