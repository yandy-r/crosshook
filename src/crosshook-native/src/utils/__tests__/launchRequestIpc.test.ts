import { beforeEach, describe, expect, it, vi } from 'vitest';
import { applyLaunchPhase } from '@/hooks/useLaunchState';
import { callCommand } from '@/lib/ipc';
import { LaunchPhase, type LaunchRequest } from '@/types/launch';
import { createDefaultProfile, DEFAULT_GAMESCOPE_CONFIG, DEFAULT_MANGOHUD_CONFIG } from '@/types/profile';
import { requestProfileLaunch } from '../launch';

vi.mock('@/lib/ipc', () => ({ callCommand: vi.fn() }));

beforeEach(() => vi.resetAllMocks());

describe('Classic launch request IPC', () => {
  it('sends the current draft and launch options to the core builder', async () => {
    const draft = createDefaultProfile();
    draft.game.executable_path = '/unsaved/draft.exe';
    const input = {
      draft,
      profileName: 'Saved profile',
      steamClientInstallPath: '/steam',
      umuDefault: 'proton',
    } as const;
    vi.mocked(callCommand).mockResolvedValue(null);

    await expect(requestProfileLaunch(input)).resolves.toBeNull();
    expect(callCommand).toHaveBeenCalledExactlyOnceWith('build_launch_request', input);
  });

  it('sends community drafts without a name or settings override', async () => {
    const draft = createDefaultProfile();
    vi.mocked(callCommand).mockResolvedValue(null);

    await requestProfileLaunch({ draft, steamClientInstallPath: '/steam' });
    expect(callCommand).toHaveBeenCalledExactlyOnceWith('build_launch_request', {
      draft,
      steamClientInstallPath: '/steam',
    });
  });

  it('fills fields omitted by Serde on the command boundary', async () => {
    const draft = createDefaultProfile();
    vi.mocked(callCommand).mockResolvedValue({
      method: 'proton_run',
      profile_name: null,
      optimizations: {},
      command_arguments: { custom_args: ['--example'] },
    });
    await expect(requestProfileLaunch({ draft, steamClientInstallPath: '' })).resolves.toEqual({
      method: 'proton_run',
      profile_name: undefined,
      custom_env_vars: {},
      optimizations: { enabled_option_ids: [] },
      command_arguments: { enabled_argument_ids: [], custom_args: ['--example'] },
      gamescope: DEFAULT_GAMESCOPE_CONFIG,
      trainer_gamescope: undefined,
      mangohud: DEFAULT_MANGOHUD_CONFIG,
    });
  });

  it('sets only the flags for each phase', () => {
    const request: LaunchRequest = {
      method: 'proton_run',
      game_path: '/game.exe',
      trainer_path: '/trainer.exe',
      trainer_host_path: '/trainer.exe',
      trainer_loading_mode: 'source_directory',
      steam: { app_id: '', compatdata_path: '', proton_path: '', steam_client_install_path: '' },
      runtime: { prefix_path: '/prefix', proton_path: '/proton', working_directory: '' },
      optimizations: { enabled_option_ids: [] },
      launch_game_only: false,
      launch_trainer_only: false,
      network_isolation: true,
      custom_env_vars: {},
      command_arguments: { enabled_argument_ids: [], custom_args: [] },
      gamescope: DEFAULT_GAMESCOPE_CONFIG,
      mangohud: DEFAULT_MANGOHUD_CONFIG,
    };
    expect(applyLaunchPhase(request, LaunchPhase.GameLaunching)).toEqual({
      ...request,
      launch_game_only: true,
      launch_trainer_only: false,
    });
    expect(applyLaunchPhase(request, LaunchPhase.TrainerLaunching)).toEqual({
      ...request,
      launch_game_only: false,
      launch_trainer_only: true,
    });
  });
});
