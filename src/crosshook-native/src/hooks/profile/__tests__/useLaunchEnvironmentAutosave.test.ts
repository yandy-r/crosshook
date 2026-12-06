import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createDefaultProfile, type GameProfile } from '@/types/profile';
import { useLaunchEnvironmentAutosave } from '../useLaunchEnvironmentAutosave';
import type { PersistEnvironmentResult, SavedEnvironment } from '../usePersistEnvironment';

type EnvRecord = Readonly<Record<string, string>>;

function buildProfile(customEnvVars: Record<string, string>): GameProfile {
  const profile = createDefaultProfile();
  profile.launch.custom_env_vars = customEnvVars;
  return profile;
}

interface HookProps {
  hasSavedSelectedProfile: boolean;
  profile: GameProfile;
  profileName: string;
  savedEnvironment?: SavedEnvironment;
}

function deferred() {
  let resolve!: (value: PersistEnvironmentResult) => void;
  const promise = new Promise<PersistEnvironmentResult>((res) => {
    resolve = res;
  });
  return { resolve, promise };
}

describe('useLaunchEnvironmentAutosave', () => {
  const persistEnvironment =
    vi.fn<(name: string, envVars: EnvRecord, expected: EnvRecord | null) => Promise<PersistEnvironmentResult>>();

  function renderAutosaveHook(initialProps: HookProps) {
    return renderHook(
      (props: HookProps) =>
        useLaunchEnvironmentAutosave({
          hasSavedSelectedProfile: props.hasSavedSelectedProfile,
          profile: props.profile,
          profileName: props.profileName,
          persistEnvironment,
          savedEnvironment: props.savedEnvironment,
        }),
      { initialProps }
    );
  }

  async function advancePastDebounce(): Promise<void> {
    await act(async () => {
      // Runs the debounce and flushes the serialized persist queue.
      await vi.advanceTimersByTimeAsync(400);
    });
  }

  function blur(result: { current: ReturnType<typeof useLaunchEnvironmentAutosave> }, next: EnvRecord) {
    act(() => {
      result.current.handleEnvironmentBlurAutoSave('key', { key: 'FOO', value: next.FOO ?? '' }, next);
    });
  }

  beforeEach(() => {
    vi.useFakeTimers();
    persistEnvironment.mockReset();
    persistEnvironment.mockImplementation(async (_name, envVars) => ({ ok: true, customEnvVars: { ...envVars } }));
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('saves only the Environment record, checked against the loaded record', async () => {
    const { result, rerender } = renderAutosaveHook({
      hasSavedSelectedProfile: true,
      profile: buildProfile({ BASE: '1' }),
      profileName: 'Test Profile',
    });

    blur(result, { BASE: '1', FOO: '1' });
    // The editor mirrors the edit into live state before blur fires; persist must still happen.
    rerender({
      hasSavedSelectedProfile: true,
      profile: buildProfile({ BASE: '1', FOO: '1' }),
      profileName: 'Test Profile',
    });
    await advancePastDebounce();

    expect(persistEnvironment).toHaveBeenCalledTimes(1);
    expect(persistEnvironment.mock.calls[0]).toEqual(['Test Profile', { BASE: '1', FOO: '1' }, { BASE: '1' }]);
  });

  it('persists env-var deletions', async () => {
    const { result } = renderAutosaveHook({
      hasSavedSelectedProfile: true,
      profile: buildProfile({ FOO: '1' }),
      profileName: 'Test Profile',
    });

    blur(result, {});
    await advancePastDebounce();

    expect(persistEnvironment.mock.calls[0]).toEqual(['Test Profile', {}, { FOO: '1' }]);
  });

  it('dedupes a second identical blur after a successful persist and checks the next edit against the saved record', async () => {
    persistEnvironment.mockImplementationOnce(async () => ({ ok: true, customEnvVars: { FOO: '1' } }));
    const { result } = renderAutosaveHook({
      hasSavedSelectedProfile: true,
      profile: buildProfile({}),
      profileName: 'Test Profile',
    });

    blur(result, { FOO: '1' });
    await advancePastDebounce();
    blur(result, { FOO: '1' });
    await advancePastDebounce();
    expect(persistEnvironment).toHaveBeenCalledTimes(1);

    blur(result, { FOO: '2' });
    await advancePastDebounce();
    expect(persistEnvironment.mock.calls[1]).toEqual(['Test Profile', { FOO: '2' }, { FOO: '1' }]);
  });

  it('retries an identical blur after a failed persist', async () => {
    persistEnvironment.mockResolvedValue({ ok: false, conflict: false, error: 'x' });
    const { result } = renderAutosaveHook({
      hasSavedSelectedProfile: true,
      profile: buildProfile({}),
      profileName: 'Test Profile',
    });

    blur(result, { FOO: '1' });
    await advancePastDebounce();
    blur(result, { FOO: '1' });
    await advancePastDebounce();

    expect(persistEnvironment).toHaveBeenCalledTimes(2);
  });

  it('keeps the expected record after a conflict so a concurrent change is never overwritten', async () => {
    persistEnvironment.mockResolvedValue({ ok: false, conflict: true, error: 'changed elsewhere' });
    const { result } = renderAutosaveHook({
      hasSavedSelectedProfile: true,
      profile: buildProfile({ BASE: '1' }),
      profileName: 'Test Profile',
    });

    blur(result, { BASE: '2' });
    await advancePastDebounce();
    blur(result, { BASE: '3' });
    await advancePastDebounce();

    expect(persistEnvironment.mock.calls.map((call) => call[2])).toEqual([{ BASE: '1' }, { BASE: '1' }]);
  });

  it('drops a scheduled save when the profile changes, then persists the new profile', async () => {
    const { result, rerender } = renderAutosaveHook({
      hasSavedSelectedProfile: true,
      profile: buildProfile({}),
      profileName: 'Old Profile',
    });

    blur(result, { FOO: '1' });
    rerender({ hasSavedSelectedProfile: true, profile: buildProfile({}), profileName: 'New Profile' });
    await advancePastDebounce();
    expect(persistEnvironment).not.toHaveBeenCalled();

    blur(result, { FOO: '1' });
    await advancePastDebounce();
    expect(persistEnvironment.mock.calls[0]).toEqual(['New Profile', { FOO: '1' }, {}]);
  });

  it('does not persist a no-op blur after a profile switch when the edit matches the newly loaded profile', async () => {
    const { result, rerender } = renderAutosaveHook({
      hasSavedSelectedProfile: true,
      profile: buildProfile({ FOO: '1' }),
      profileName: 'Old Profile',
    });
    rerender({ hasSavedSelectedProfile: true, profile: buildProfile({ FOO: '1' }), profileName: 'New Profile' });

    blur(result, { FOO: '1' });
    await advancePastDebounce();
    expect(persistEnvironment).not.toHaveBeenCalled();

    blur(result, { FOO: '2' });
    await advancePastDebounce();
    expect(persistEnvironment.mock.calls[0]).toEqual(['New Profile', { FOO: '2' }, { FOO: '1' }]);
  });

  it('runs overlapping persists one at a time, each checked against the previous save', async () => {
    const first = deferred();
    persistEnvironment.mockReturnValueOnce(first.promise);
    const { result } = renderAutosaveHook({
      hasSavedSelectedProfile: true,
      profile: buildProfile({}),
      profileName: 'Test Profile',
    });

    blur(result, { FOO: 'A' });
    await advancePastDebounce();
    blur(result, { FOO: 'B' });
    await advancePastDebounce();
    // The second persist waits for the first instead of racing it.
    expect(persistEnvironment).toHaveBeenCalledTimes(1);

    await act(async () => {
      first.resolve({ ok: true, customEnvVars: { FOO: 'A' } });
      await vi.advanceTimersByTimeAsync(0);
    });

    expect(persistEnvironment).toHaveBeenCalledTimes(2);
    expect(persistEnvironment.mock.calls[1]).toEqual(['Test Profile', { FOO: 'B' }, { FOO: 'A' }]);
  });

  it('does not schedule a persist when the selected profile is unsaved', async () => {
    const { result } = renderAutosaveHook({
      hasSavedSelectedProfile: false,
      profile: buildProfile({}),
      profileName: 'Test Profile',
    });

    blur(result, { FOO: '1' });
    await advancePastDebounce();

    expect(persistEnvironment).not.toHaveBeenCalled();
  });

  it('checks the next persist against the record the editor reloaded or manually saved', async () => {
    const props = {
      hasSavedSelectedProfile: true,
      profile: buildProfile({}),
      profileName: 'Test Profile',
      savedEnvironment: { customEnvVars: {} },
    };
    const { result, rerender } = renderAutosaveHook(props);

    // A manual save (or reload) of the same profile stored a new record.
    rerender({ ...props, profile: buildProfile({ SAVED: '1' }), savedEnvironment: { customEnvVars: { SAVED: '1' } } });
    blur(result, { SAVED: '1', FOO: '1' });
    await advancePastDebounce();

    expect(persistEnvironment.mock.calls[0][2]).toEqual({ SAVED: '1' });
  });

  it('a remounted autosave is checked against the shared record of its own last write', async () => {
    const first = renderAutosaveHook({
      hasSavedSelectedProfile: true,
      profile: buildProfile({}),
      profileName: 'Test Profile',
      savedEnvironment: { customEnvVars: {} },
    });
    blur(first.result, { FOO: '1' });
    await advancePastDebounce();
    first.unmount();

    // useProfile publishes the successful write as the shared stored record.
    const second = renderAutosaveHook({
      hasSavedSelectedProfile: true,
      profile: buildProfile({ FOO: '1' }),
      profileName: 'Test Profile',
      savedEnvironment: { customEnvVars: { FOO: '1' } },
    });
    blur(second.result, { FOO: '2' });
    await advancePastDebounce();

    expect(persistEnvironment.mock.calls[1]).toEqual(['Test Profile', { FOO: '2' }, { FOO: '1' }]);
  });

  it('rebases a pending save onto the live draft when a newer stored record arrives before it runs', async () => {
    const props = {
      hasSavedSelectedProfile: true,
      profile: buildProfile({ A: '1' }),
      profileName: 'Test Profile',
      savedEnvironment: { customEnvVars: { A: '1' } },
    };
    const { result, rerender } = renderAutosaveHook(props);

    blur(result, { A: '2' });
    // Before the debounce fires, the editor learns a newer stored record (e.g. a
    // ProtonDB accept added B) and the draft reflects both.
    rerender({
      ...props,
      profile: buildProfile({ A: '2', B: '1' }),
      savedEnvironment: { customEnvVars: { A: '1', B: '1' } },
    });
    await advancePastDebounce();

    expect(persistEnvironment.mock.calls[0]).toEqual(['Test Profile', { A: '2', B: '1' }, { A: '1', B: '1' }]);
  });

  it('keeps a newer stored record over a late autosave result', async () => {
    const first = deferred();
    persistEnvironment.mockReturnValueOnce(first.promise);
    const props = {
      hasSavedSelectedProfile: true,
      profile: buildProfile({}),
      profileName: 'Test Profile',
      savedEnvironment: { customEnvVars: {} },
    };
    const { result, rerender } = renderAutosaveHook(props);

    blur(result, { FOO: '1' });
    await advancePastDebounce();
    // A reload lands while the save is still in flight.
    rerender({
      ...props,
      profile: buildProfile({ FOO: 'reloaded' }),
      savedEnvironment: { customEnvVars: { FOO: 'reloaded' } },
    });
    await act(async () => {
      first.resolve({ ok: true, customEnvVars: { FOO: '1' } });
      await vi.advanceTimersByTimeAsync(0);
    });

    blur(result, { FOO: '2' });
    await advancePastDebounce();
    expect(persistEnvironment.mock.calls[1][2]).toEqual({ FOO: 'reloaded' });
  });

  it('reports a conflict in environmentSaveError until a save succeeds', async () => {
    persistEnvironment.mockResolvedValueOnce({ ok: false, conflict: true, error: 'changed elsewhere' });
    const { result } = renderAutosaveHook({
      hasSavedSelectedProfile: true,
      profile: buildProfile({}),
      profileName: 'Test Profile',
    });

    blur(result, { FOO: '1' });
    await advancePastDebounce();
    expect(result.current.environmentSaveError).toBe('changed elsewhere');

    blur(result, { FOO: '2' });
    await advancePastDebounce();
    expect(result.current.environmentSaveError).toBeNull();
  });
});
