import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { LaunchRequest } from '@/types/launch';
import { createDefaultProfile } from '@/types/profile';
import { requestProfileLaunch } from '@/utils/launch';
import { useProfileLaunchRequest } from '../useProfileLaunchRequest';

vi.mock('@/utils/launch', () => ({ requestProfileLaunch: vi.fn() }));

beforeEach(() => vi.resetAllMocks());

function draftWithPath(path: string) {
  const draft = createDefaultProfile();
  draft.game.executable_path = path;
  return draft;
}

function requestFor(path: string): LaunchRequest {
  return {
    method: 'proton_run',
    game_path: path,
    trainer_path: '',
    trainer_host_path: '',
    trainer_loading_mode: 'source_directory',
    steam: { app_id: '', compatdata_path: '', proton_path: '', steam_client_install_path: '' },
    runtime: { prefix_path: '', proton_path: '', working_directory: '' },
    optimizations: { enabled_option_ids: [] },
    command_arguments: { enabled_argument_ids: [], custom_args: [] },
    launch_game_only: false,
    launch_trainer_only: false,
    custom_env_vars: {},
    network_isolation: true,
    gamescope: createDefaultProfile().launch.gamescope,
    mangohud: createDefaultProfile().launch.mangohud,
  };
}

describe('useProfileLaunchRequest', () => {
  it('hides the previous request immediately and discards out-of-order responses', async () => {
    const stale = Promise.withResolvers<LaunchRequest>();
    const latest = Promise.withResolvers<LaunchRequest>();
    vi.mocked(requestProfileLaunch)
      .mockResolvedValueOnce(requestFor('/first.exe'))
      .mockReturnValueOnce(stale.promise)
      .mockReturnValueOnce(latest.promise);
    const { result, rerender } = renderHook(
      ({ draft }) => useProfileLaunchRequest(draft, '/steam', 'profile', 'auto'),
      { initialProps: { draft: draftWithPath('/first.exe') } }
    );
    await waitFor(() => expect(result.current.request?.game_path).toBe('/first.exe'));

    rerender({ draft: draftWithPath('/second.exe') });
    expect(result.current).toEqual({ request: null, error: null, loading: true });
    rerender({ draft: draftWithPath('/third.exe') });
    await act(async () => {
      latest.resolve(requestFor('/third.exe'));
    });
    await act(async () => {
      stale.resolve(requestFor('/second.exe'));
    });
    expect(result.current.request?.game_path).toBe('/third.exe');
  });

  it('surfaces a builder failure and clears it for an incomplete draft', async () => {
    vi.mocked(requestProfileLaunch).mockRejectedValueOnce('Profile request failed');
    const { result, rerender } = renderHook(
      ({ draft }) => useProfileLaunchRequest(draft, '/steam', 'profile', 'auto'),
      { initialProps: { draft: draftWithPath('/game.exe') } }
    );
    await waitFor(() =>
      expect(result.current).toEqual({
        request: null,
        error: 'Profile request failed',
        loading: false,
      })
    );

    rerender({ draft: draftWithPath(' ') });
    expect(result.current).toEqual({ request: null, error: null, loading: false });
    expect(requestProfileLaunch).toHaveBeenCalledTimes(1);
  });
});
