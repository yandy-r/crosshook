import { useCallback } from 'react';
import { callCommand } from '@/lib/ipc';
import type { EnvironmentSaveResult } from '../../types/profile';
import { formatInvokeError } from './formatInvokeError';
import type { EnqueueProfileWrite } from './useProfileCrud';

export const ENVIRONMENT_CONFLICT_MESSAGE =
  'Environment variables were changed elsewhere, so this edit was not saved. Reload the profile to see the latest values.';

/** The stored Environment record as the editor last loaded or saved it. */
export type SavedEnvironment = Readonly<{ customEnvVars: Readonly<Record<string, string>> }>;

export type PersistEnvironmentResult =
  | { ok: true; customEnvVars: Record<string, string> }
  | { ok: false; conflict: boolean; error: string };

/**
 * Saves only the Environment record of a stored profile. `expected` is the
 * record the editor last saw (runtime-only); the backend declines the write
 * when the stored record differs, and leaves every other field as stored.
 */
export type PersistEnvironment = (
  name: string,
  customEnvVars: Readonly<Record<string, string>>,
  expected: Readonly<Record<string, string>> | null
) => Promise<PersistEnvironmentResult>;

interface UsePersistEnvironmentOptions {
  enqueueProfileWrite?: EnqueueProfileWrite;
  setError: (message: string | null) => void;
  /** Called with the trimmed name and the record as saved after each successful write. */
  onSaved?: (name: string, customEnvVars: Readonly<Record<string, string>>) => void;
}

export function usePersistEnvironment({
  enqueueProfileWrite,
  setError,
  onSaved,
}: UsePersistEnvironmentOptions): PersistEnvironment {
  return useCallback<PersistEnvironment>(
    async (name, customEnvVars, expected) => {
      const trimmedName = name.trim();
      const save = () =>
        callCommand<EnvironmentSaveResult>('profile_save_environment', {
          name: trimmedName,
          customEnvVars: { ...customEnvVars },
          expectedCustomEnvVars: expected === null ? null : { ...expected },
        });
      try {
        const result = enqueueProfileWrite ? await enqueueProfileWrite(save) : await save();
        if (result.status === 'conflict') {
          setError(ENVIRONMENT_CONFLICT_MESSAGE);
          return { ok: false, conflict: true, error: ENVIRONMENT_CONFLICT_MESSAGE };
        }
        onSaved?.(trimmedName, result.custom_env_vars);
        return { ok: true, customEnvVars: result.custom_env_vars };
      } catch (err) {
        const message = formatInvokeError(err);
        setError(message);
        return { ok: false, conflict: false, error: message };
      }
    },
    [enqueueProfileWrite, onSaved, setError]
  );
}
