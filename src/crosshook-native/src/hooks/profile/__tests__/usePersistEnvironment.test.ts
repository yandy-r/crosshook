import { renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ENVIRONMENT_CONFLICT_MESSAGE, usePersistEnvironment } from '../usePersistEnvironment';

const callCommandMock = vi.fn();
vi.mock('@/lib/ipc', () => ({
  callCommand: (name: string, args?: unknown) => callCommandMock(name, args),
}));

describe('usePersistEnvironment', () => {
  const setError = vi.fn();

  beforeEach(() => {
    callCommandMock.mockReset();
    setError.mockReset();
  });

  it('invokes profile_save_environment with camelCase keys through the profile write queue', async () => {
    callCommandMock.mockResolvedValue({ status: 'saved', custom_env_vars: { FOO: '1' } });
    const enqueue = vi.fn(<T>(fn: () => Promise<T>) => fn());
    const { result } = renderHook(() => usePersistEnvironment({ enqueueProfileWrite: enqueue, setError }));

    const saved = await result.current(' Game ', { FOO: '1' }, {});

    expect(enqueue).toHaveBeenCalledTimes(1);
    expect(callCommandMock).toHaveBeenCalledWith('profile_save_environment', {
      name: 'Game',
      customEnvVars: { FOO: '1' },
      expectedCustomEnvVars: {},
    });
    expect(callCommandMock.mock.calls.some(([name]) => name === 'profile_save')).toBe(false);
    expect(saved).toEqual({ ok: true, customEnvVars: { FOO: '1' } });
    expect(setError).not.toHaveBeenCalled();
  });

  it('reports a successful write to onSaved and nothing on a conflict', async () => {
    const onSaved = vi.fn();
    callCommandMock.mockResolvedValueOnce({ status: 'saved', custom_env_vars: { FOO: '1' } });
    callCommandMock.mockResolvedValueOnce({ status: 'conflict', custom_env_vars: { FOO: 'x' } });
    const { result } = renderHook(() => usePersistEnvironment({ setError, onSaved }));

    await result.current(' Game ', { FOO: '1' }, {});
    await result.current('Game', { FOO: '2' }, {});

    expect(onSaved.mock.calls).toEqual([['Game', { FOO: '1' }]]);
  });

  it('reports a conflict without treating it as saved', async () => {
    callCommandMock.mockResolvedValue({ status: 'conflict', custom_env_vars: { FOO: 'elsewhere' } });
    const { result } = renderHook(() => usePersistEnvironment({ setError }));

    const saved = await result.current('Game', { FOO: 'mine' }, { FOO: '1' });

    expect(saved).toEqual({ ok: false, conflict: true, error: ENVIRONMENT_CONFLICT_MESSAGE });
    expect(setError).toHaveBeenCalledWith(ENVIRONMENT_CONFLICT_MESSAGE);
  });

  it('surfaces an IPC failure as an error', async () => {
    callCommandMock.mockRejectedValue(new Error('profile not found'));
    const { result } = renderHook(() => usePersistEnvironment({ setError }));

    const saved = await result.current('Game', { FOO: '1' }, null);

    expect(saved).toMatchObject({ ok: false, conflict: false });
    expect(setError).toHaveBeenCalledTimes(1);
  });
});
