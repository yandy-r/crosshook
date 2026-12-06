// Profile mutation handlers: save, save variants, delete, duplicate, rename, favorites, import/export.
// See `lib/mocks/README.md`.
// All error messages MUST start with `[dev-mock]` to participate in the
// `.github/workflows/release.yml` "Verify no mock code in production bundle"
// sentinel.

import type { LaunchCommandArguments } from '../../../types/launch-command-arguments';
import type {
  DuplicateProfileResult,
  EnvironmentSaveResult,
  GameProfile,
  GamescopeConfig,
  MangoHudConfig,
} from '../../../types/profile';
import { createDefaultProfile } from '../../../types/profile';
import { envVarSignature } from '../../../utils/envVarSignature';
import { getStore } from '../store';
import { camelCaseArgsOnly } from './ipcArgs';
import { profileFavorites, seedDemoProfiles } from './profile-core';
import { appendRevision } from './profile-history';
import { emitProfilesChanged, withProfileFixtureGate } from './profile-utils';
import type { Handler } from './types';

export function registerProfileMutations(map: Map<string, Handler>): void {
  map.set(
    'profile_save',
    withProfileFixtureGate('profile_save', async (args) => {
      const { name, data } = args as { name: string; data: GameProfile };
      const trimmed = name.trim();
      if (!trimmed) {
        throw new Error('[dev-mock] profile_save: name is required');
      }
      const store = getStore();
      store.profiles.set(trimmed, structuredClone(data));
      appendRevision(trimmed, 'manual_save');
      emitProfilesChanged({ reason: { kind: 'saved' }, names: [trimmed] });
      return null;
    })
  );

  map.set(
    'profile_save_command_arguments',
    withProfileFixtureGate('profile_save_command_arguments', async (args) => {
      // Invoke key is camelCase (`commandArguments`) — Tauri maps it to the
      // snake_case Rust param `command_arguments`. Mirror the real boundary.
      const { name, commandArguments } = args as {
        name: string;
        commandArguments: LaunchCommandArguments;
      };
      const trimmed = name.trim();
      const store = getStore();
      const existing = store.profiles.get(trimmed);
      if (!existing) {
        throw new Error(`[dev-mock] profile_save_command_arguments: profile not found: ${trimmed}`);
      }
      const updated: GameProfile = {
        ...existing,
        launch: {
          ...existing.launch,
          command_arguments: {
            enabled_argument_ids: [...commandArguments.enabled_argument_ids],
            custom_args: [...commandArguments.custom_args],
          },
        },
      };
      store.profiles.set(trimmed, updated);
      appendRevision(trimmed, 'launch_command_arguments_save');
      emitProfilesChanged({ reason: { kind: 'saved' }, names: [trimmed] });
      return null;
    })
  );

  map.set(
    'profile_save_environment',
    withProfileFixtureGate(
      'profile_save_environment',
      camelCaseArgsOnly('profile_save_environment', async (args) => {
        // Mirrors `ProfileWriter::save_environment`: replace only the
        // Environment record of the stored profile, declining when it no
        // longer matches the record the editor last saw.
        const { name, customEnvVars, expectedCustomEnvVars } = args as {
          name: string;
          customEnvVars: Record<string, string>;
          expectedCustomEnvVars: Record<string, string> | null;
        };
        const trimmed = name.trim();
        const store = getStore();
        const existing = store.profiles.get(trimmed);
        if (!existing) {
          throw new Error(`[dev-mock] profile_save_environment: profile not found: ${trimmed}`);
        }
        const stored = { ...existing.launch.custom_env_vars };
        if (expectedCustomEnvVars && envVarSignature(expectedCustomEnvVars) !== envVarSignature(stored)) {
          return { status: 'conflict', custom_env_vars: stored } satisfies EnvironmentSaveResult;
        }
        const updated: GameProfile = {
          ...existing,
          launch: { ...existing.launch, custom_env_vars: { ...customEnvVars } },
        };
        store.profiles.set(trimmed, updated);
        appendRevision(trimmed, 'manual_save');
        emitProfilesChanged({ reason: { kind: 'saved' }, names: [trimmed] });
        return { status: 'saved', custom_env_vars: { ...customEnvVars } } satisfies EnvironmentSaveResult;
      })
    )
  );

  map.set(
    'profile_save_launch_optimizations',
    withProfileFixtureGate('profile_save_launch_optimizations', async (args) => {
      const { name, optimizations } = args as {
        name: string;
        optimizations: { enabled_option_ids: string[]; switch_active_preset?: string };
      };
      const trimmed = name.trim();
      const store = getStore();
      const existing = store.profiles.get(trimmed);
      if (!existing) {
        throw new Error(`[dev-mock] profile_save_launch_optimizations: profile not found: ${trimmed}`);
      }
      const updated: GameProfile = {
        ...existing,
        launch: {
          ...existing.launch,
          optimizations: { enabled_option_ids: [...optimizations.enabled_option_ids] },
          ...(optimizations.switch_active_preset !== undefined
            ? { active_preset: optimizations.switch_active_preset }
            : {}),
        },
      };
      store.profiles.set(trimmed, updated);
      appendRevision(trimmed, 'launch_optimization_save');
      emitProfilesChanged({ reason: { kind: 'saved' }, names: [trimmed] });
      return null;
    })
  );

  map.set(
    'profile_save_gamescope_config',
    withProfileFixtureGate('profile_save_gamescope_config', async (args) => {
      const { name, config } = args as { name: string; config: GamescopeConfig };
      const trimmed = name.trim();
      const store = getStore();
      const existing = store.profiles.get(trimmed);
      if (!existing) {
        throw new Error(`[dev-mock] profile_save_gamescope_config: profile not found: ${trimmed}`);
      }
      store.profiles.set(trimmed, {
        ...existing,
        launch: { ...existing.launch, gamescope: structuredClone(config) },
      });
      appendRevision(trimmed, 'manual_save');
      emitProfilesChanged({ reason: { kind: 'saved' }, names: [trimmed] });
      return null;
    })
  );

  map.set(
    'profile_save_trainer_gamescope_config',
    withProfileFixtureGate('profile_save_trainer_gamescope_config', async (args) => {
      const { name, config } = args as { name: string; config: GamescopeConfig };
      const trimmed = name.trim();
      const store = getStore();
      const existing = store.profiles.get(trimmed);
      if (!existing) {
        throw new Error(`[dev-mock] profile_save_trainer_gamescope_config: profile not found: ${trimmed}`);
      }
      store.profiles.set(trimmed, {
        ...existing,
        launch: { ...existing.launch, trainer_gamescope: structuredClone(config) },
      });
      appendRevision(trimmed, 'manual_save');
      emitProfilesChanged({ reason: { kind: 'saved' }, names: [trimmed] });
      return null;
    })
  );

  map.set(
    'profile_save_mangohud_config',
    withProfileFixtureGate('profile_save_mangohud_config', async (args) => {
      const { name, config } = args as { name: string; config: MangoHudConfig };
      const trimmed = name.trim();
      const store = getStore();
      const existing = store.profiles.get(trimmed);
      if (!existing) {
        throw new Error(`[dev-mock] profile_save_mangohud_config: profile not found: ${trimmed}`);
      }
      store.profiles.set(trimmed, {
        ...existing,
        launch: { ...existing.launch, mangohud: structuredClone(config) },
      });
      appendRevision(trimmed, 'manual_save');
      emitProfilesChanged({ reason: { kind: 'saved' }, names: [trimmed] });
      return null;
    })
  );

  map.set(
    'profile_delete',
    withProfileFixtureGate('profile_delete', async (args) => {
      const { name } = args as { name: string };
      const trimmed = name.trim();
      const store = getStore();
      if (!store.profiles.has(trimmed)) {
        throw new Error(`[dev-mock] profile_delete: profile not found: ${trimmed}`);
      }
      store.profiles.delete(trimmed);
      profileFavorites.delete(trimmed);
      // Import from profile-history to clean up history
      const { profileConfigHistory } = await import('./profile-history');
      profileConfigHistory.delete(trimmed);
      if (store.activeProfileId === trimmed) {
        store.activeProfileId = store.profiles.size > 0 ? (store.profiles.keys().next().value ?? null) : null;
      }
      emitProfilesChanged({ reason: { kind: 'deleted' }, names: [trimmed] });
      return null;
    })
  );

  map.set(
    'profile_duplicate',
    withProfileFixtureGate('profile_duplicate', async (args) => {
      const { name } = args as { name: string };
      const trimmed = name.trim();
      const store = getStore();
      const source = store.profiles.get(trimmed);
      if (!source) {
        throw new Error(`[dev-mock] profile_duplicate: profile not found: ${trimmed}`);
      }

      // Generate a unique copy name (mirrors Rust copy-name logic)
      let copyName = `${trimmed} (Copy)`;
      let counter = 2;
      while (store.profiles.has(copyName)) {
        copyName = `${trimmed} (Copy ${counter})`;
        counter++;
      }

      const copy = structuredClone(source);
      copy.game = { ...copy.game, name: copyName };
      store.profiles.set(copyName, copy);
      appendRevision(copyName, 'manual_save');

      const result: DuplicateProfileResult = {
        name: copyName,
        profile: structuredClone(copy),
      };
      emitProfilesChanged({ reason: { kind: 'duplicated' }, names: [copyName] });
      return result;
    })
  );

  map.set(
    'profile_rename',
    withProfileFixtureGate('profile_rename', async (args) => {
      const { oldName, newName } = args as { oldName: string; newName: string };
      const trimmedOld = oldName.trim();
      const trimmedNew = newName.trim();
      if (!trimmedNew) {
        throw new Error('[dev-mock] profile_rename: new name must not be empty');
      }
      const store = getStore();
      const existing = store.profiles.get(trimmedOld);
      if (!existing) {
        throw new Error(`[dev-mock] profile_rename: profile not found: ${trimmedOld}`);
      }
      // Same-name rename is a backend no-op: no write, no launcher cleanup, no event.
      if (trimmedNew === trimmedOld) {
        return false;
      }
      if (store.profiles.has(trimmedNew)) {
        throw new Error(`[dev-mock] profile_rename: a profile named "${trimmedNew}" already exists`);
      }

      // Mirrors backend launcher cleanup: native profiles never export launchers, and
      // an exported launcher requires a trainer path.
      const hadLauncher = existing.launch.method !== 'native' && existing.trainer.path.trim() !== '';

      const renamed = structuredClone(existing);
      renamed.game = { ...renamed.game, name: trimmedNew };
      store.profiles.set(trimmedNew, renamed);
      store.profiles.delete(trimmedOld);

      if (profileFavorites.has(trimmedOld)) {
        profileFavorites.delete(trimmedOld);
        profileFavorites.add(trimmedNew);
      }

      // Import from profile-history to handle history migration
      const { profileConfigHistory } = await import('./profile-history');
      const historyRows = profileConfigHistory.get(trimmedOld);
      if (historyRows !== undefined) {
        profileConfigHistory.set(trimmedNew, historyRows);
        profileConfigHistory.delete(trimmedOld);
      }

      if (store.activeProfileId === trimmedOld) {
        store.activeProfileId = trimmedNew;
      }

      emitProfilesChanged({ reason: { kind: 'renamed', from: trimmedOld }, names: [trimmedNew] });
      return hadLauncher;
    })
  );

  map.set(
    'profile_set_favorite',
    withProfileFixtureGate('profile_set_favorite', async (args) => {
      const { name, favorite } = args as { name: string; favorite: boolean };
      const trimmed = name.trim();
      if (favorite) {
        profileFavorites.add(trimmed);
      } else {
        profileFavorites.delete(trimmed);
      }
      emitProfilesChanged({ reason: { kind: 'favorite_toggled' }, names: [trimmed] });
      return null;
    })
  );

  map.set('_mock_add_profile', async (args) => {
    const { profileName, gameName } = args as { profileName: string; gameName: string };
    const trimmedProfileName = profileName.trim();
    const trimmedGameName = gameName.trim();
    if (!trimmedProfileName || !trimmedGameName) {
      throw new Error('[dev-mock] _mock_add_profile: profileName and gameName are required');
    }

    seedDemoProfiles();
    const store = getStore();
    const source =
      Array.from(store.profiles.values()).find((profile) => profile.game.name === trimmedGameName) ??
      createDefaultProfile();
    const profile = structuredClone(source);
    profile.game = {
      ...profile.game,
      name: trimmedGameName,
      executable_path:
        profile.game.executable_path || `/home/devuser/Games/${trimmedGameName.replace(/\s+/g, '')}/game.exe`,
    };
    const existingTrainer = profile.trainer ?? {};
    profile.trainer = {
      ...existingTrainer,
      path: existingTrainer.path || `/home/devuser/Trainers/${trimmedGameName.replace(/\s+/g, '')}/trainer.exe`,
    };
    const existingRuntime = profile.runtime ?? {};
    profile.runtime = {
      ...existingRuntime,
      prefix_path: existingRuntime.prefix_path || `/home/devuser/.local/share/crosshook/prefixes/${trimmedGameName}`,
      proton_path: existingRuntime.proton_path || '/home/devuser/.steam/root/compatibilitytools.d/GE-Proton',
    };
    store.profiles.set(trimmedProfileName, profile);
    emitProfilesChanged({ reason: { kind: 'saved' }, names: [trimmedProfileName] });
    return null;
  });

  map.set('_mock_remove_profile', async (args) => {
    const { profileName } = args as { profileName: string };
    const trimmedProfileName = profileName.trim();
    if (!trimmedProfileName) {
      throw new Error('[dev-mock] _mock_remove_profile: profileName is required');
    }

    const store = getStore();
    store.profiles.delete(trimmedProfileName);
    profileFavorites.delete(trimmedProfileName);
    if (store.activeProfileId === trimmedProfileName) {
      store.activeProfileId = store.profiles.size > 0 ? (store.profiles.keys().next().value ?? null) : null;
    }
    emitProfilesChanged({ reason: { kind: 'deleted' }, names: [trimmedProfileName] });
    return null;
  });

  map.set(
    'profile_export_toml',
    withProfileFixtureGate('profile_export_toml', async (args) => {
      const { name, data, includeHooks } = args as {
        name: string;
        data: GameProfile;
        includeHooks?: boolean;
      };
      const hookSuffix =
        includeHooks && ((data.pre_launch_hooks?.length ?? 0) > 0 || (data.post_exit_hooks?.length ?? 0) > 0)
          ? `\n[[pre_launch_hooks]]\nname = "Mock Hook"\npath = "/tmp/mock-hook.sh"\n`
          : '';
      return `# CrossHook Profile Export\n# Profile: ${name}\n[game]\nname = "${data.game.name}"\nexecutable_path = "${data.game.executable_path}"${hookSuffix}`;
    })
  );
}
