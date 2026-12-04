/**
 * Focused tests for useLaunchState: resetLaunchSession and the stored trainer-hash update.
 *
 * resetLaunchSession must best-effort cancel backend launch sessions via
 * `launch_reset_sessions` (keyed by the current profile name) and always
 * reset local launch state — even when the backend command rejects.
 */
import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { TRAINER_HASH_BASELINE_NOT_SAVED } from '@/constants/offline';
import { makeLaunchRequest } from '@/test/fixtures';
import type { OfflineReadinessReport } from '@/types';
import { LaunchPhase } from '@/types';
import { useLaunchState } from '../useLaunchState';

const callCommandMock = vi.fn();

vi.mock('@/lib/ipc', () => ({
  callCommand: (name: string, args?: unknown) => callCommandMock(name, args),
}));

vi.mock('@/lib/events', () => ({
  subscribeEvent: vi.fn((): Promise<() => void> => Promise.resolve(() => {})),
}));

const readinessReport: OfflineReadinessReport = {
  profile_name: 'Synthetic Quest',
  score: 100,
  readiness_state: 'ready',
  trainer_type: 'exe',
  checks: [],
  blocking_reasons: [],
  checked_at: '2026-07-02T12:00:00.000Z',
};

function mockCommands(overrides: Record<string, () => Promise<unknown>> = {}): void {
  callCommandMock.mockImplementation(async (name: string) => {
    const override = overrides[name];
    if (override) {
      return override();
    }
    switch (name) {
      case 'check_offline_readiness':
        return readinessReport;
      case 'list_running_sessions':
        return { sessions: [], seq: 0 };
      case 'validate_launch':
        return null;
      case 'launch_game':
        return {
          succeeded: true,
          message: 'Game launch started.',
          helper_log_path: '/tmp/game.log',
          session_id: 'game-session-1',
          warnings: [],
        };
      case 'launch_reset_sessions':
        return 1;
      default:
        throw new Error(`unexpected command: ${name}`);
    }
  });
}

function renderLaunchState() {
  return renderHook(() =>
    useLaunchState({
      profileId: 'Synthetic Quest',
      profileName: 'Synthetic Quest',
      method: 'proton_run',
      request: makeLaunchRequest(),
    })
  );
}

describe('useLaunchState resetLaunchSession', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockCommands();
  });

  it('invokes launch_reset_sessions with the profile name and resets local state', async () => {
    const { result } = renderLaunchState();

    await act(async () => {
      await result.current.launchGame();
    });
    expect(result.current.phase).toBe(LaunchPhase.WaitingForTrainer);

    await act(async () => {
      await result.current.resetLaunchSession();
    });

    expect(callCommandMock).toHaveBeenCalledWith('launch_reset_sessions', { profileName: 'Synthetic Quest' });
    expect(result.current.phase).toBe(LaunchPhase.Idle);
  });

  it('still resets local state when the backend reset command rejects', async () => {
    mockCommands({
      launch_reset_sessions: () => Promise.reject(new Error('registry unavailable')),
    });
    const { result } = renderLaunchState();

    await act(async () => {
      await result.current.launchGame();
    });
    expect(result.current.phase).toBe(LaunchPhase.WaitingForTrainer);

    await act(async () => {
      await result.current.resetLaunchSession();
    });

    expect(callCommandMock).toHaveBeenCalledWith('launch_reset_sessions', { profileName: 'Synthetic Quest' });
    expect(result.current.phase).toBe(LaunchPhase.Idle);
  });

  it('does not resurrect launch state when resetLaunchSession resolves before an in-flight launchGame', async () => {
    let resolveLaunchGame: (value: unknown) => void = () => {};
    const pendingLaunchGame = new Promise((resolve) => {
      resolveLaunchGame = resolve;
    });
    mockCommands({
      launch_game: () => pendingLaunchGame,
      launch_reset_sessions: () => Promise.resolve(0),
    });
    const { result } = renderLaunchState();

    let launchGamePromise: Promise<void> = Promise.resolve();
    act(() => {
      launchGamePromise = result.current.launchGame();
    });

    // Wait until launchGame has actually reached the pending backend call.
    await waitFor(() => {
      expect(callCommandMock).toHaveBeenCalledWith('launch_game', expect.anything());
    });

    await act(async () => {
      await result.current.resetLaunchSession();
    });
    expect(result.current.phase).toBe(LaunchPhase.Idle);

    await act(async () => {
      resolveLaunchGame({
        succeeded: true,
        message: 'Game launch started.',
        helper_log_path: '/tmp/game.log',
        session_id: 'game-session-1',
        warnings: [],
      });
      await launchGamePromise;
    });

    // The reset invalidated launchGame's generation — its late success must
    // not resurrect WaitingForTrainer/SessionActive.
    expect(result.current.phase).toBe(LaunchPhase.Idle);
  });

  it('schedules no timers on mount', async () => {
    vi.useFakeTimers();
    renderLaunchState();
    await act(async () => {
      await Promise.resolve();
    });

    expect(vi.getTimerCount()).toBe(0);
  });
});

describe('useLaunchState updateStoredTrainerHash', () => {
  const mismatch = {
    message: 'The trainer changed since its hash was stored.',
    help: 'Update the stored hash if you replaced the trainer.',
    severity: 'warning' as const,
    code: 'trainer_hash_mismatch',
  };

  async function launchWithMismatch(verify: () => Promise<unknown>) {
    vi.clearAllMocks();
    mockCommands({
      launch_game: async () => ({
        succeeded: true,
        message: 'Game launch started.',
        helper_log_path: '/tmp/game.log',
        session_id: 'game-session-1',
        warnings: [mismatch],
      }),
      verify_trainer_hash: verify,
    });
    const hook = renderLaunchState();
    await act(async () => {
      await hook.result.current.launchGame();
    });
    expect(hook.result.current.launchPathWarnings).toEqual([mismatch]);
    await act(async () => {
      await hook.result.current.updateStoredTrainerHash();
    });
    return hook.result.current.launchPathWarnings;
  }

  it('resolves the mismatch when the new baseline is stored', async () => {
    const warnings = await launchWithMismatch(async () => ({ hash: 'abc', from_cache: false, file_size: 3 }));

    expect(warnings).toEqual([]);
  });

  it('keeps the mismatch and says why when the baseline could not be saved', async () => {
    const warnings = await launchWithMismatch(async () => ({
      hash: 'abc',
      from_cache: false,
      file_size: 3,
      uncached: true,
    }));

    expect(warnings.map((w) => w.code)).toEqual(['trainer_hash_mismatch', 'trainer_hash_verify_failed']);
    expect(warnings[1]?.message).toBe(`Could not update stored trainer hash: ${TRAINER_HASH_BASELINE_NOT_SAVED}`);
  });
});
