import { callCommand } from '../lib/ipc';
import type { LaunchRequest, ResolvedLaunchMethod } from '../types/launch';
import { DEFAULT_LAUNCH_COMMAND_ARGUMENTS } from '../types/launch-command-arguments';
import { DEFAULT_GAMESCOPE_CONFIG, DEFAULT_MANGOHUD_CONFIG, type GameProfile } from '../types/profile';
import type { UmuPreference } from '../types/settings';

export interface LaunchRequestInput {
  draft: GameProfile;
  steamClientInstallPath?: string;
  profileName?: string;
  umuDefault?: UmuPreference;
  methodOverride?: ResolvedLaunchMethod;
}

type LaunchRequestWire = Omit<
  LaunchRequest,
  | 'profile_name'
  | 'optimizations'
  | 'command_arguments'
  | 'custom_env_vars'
  | 'gamescope'
  | 'trainer_gamescope'
  | 'mangohud'
> & {
  profile_name?: string | null;
  optimizations: Partial<LaunchRequest['optimizations']>;
  command_arguments?: Partial<LaunchRequest['command_arguments']>;
  custom_env_vars?: LaunchRequest['custom_env_vars'];
  gamescope?: Partial<LaunchRequest['gamescope']>;
  trainer_gamescope?: Partial<LaunchRequest['gamescope']>;
  mangohud?: LaunchRequest['mangohud'];
};

/** Construct a phase-neutral request using the active draft, including unsaved edits. */
export async function requestProfileLaunch(input: LaunchRequestInput): Promise<LaunchRequest | null> {
  const request = await callCommand<LaunchRequestWire | null>('build_launch_request', { ...input });
  if (!request) return null;
  return {
    ...request,
    profile_name: request.profile_name ?? undefined,
    optimizations: { enabled_option_ids: request.optimizations.enabled_option_ids ?? [] },
    command_arguments: { ...DEFAULT_LAUNCH_COMMAND_ARGUMENTS, ...request.command_arguments },
    custom_env_vars: request.custom_env_vars ?? {},
    gamescope: { ...DEFAULT_GAMESCOPE_CONFIG, ...request.gamescope },
    trainer_gamescope: request.trainer_gamescope
      ? { ...DEFAULT_GAMESCOPE_CONFIG, ...request.trainer_gamescope }
      : undefined,
    mangohud: request.mangohud ?? DEFAULT_MANGOHUD_CONFIG,
  };
}

export function configuredLaunchMethod(method: string): ResolvedLaunchMethod | null {
  const value = method.trim();
  return value === 'steam_applaunch' || value === 'proton_run' || value === 'native' ? value : null;
}
