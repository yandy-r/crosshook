import { useEffect, useMemo, useState } from 'react';
import type { LaunchRequest } from '../types/launch';
import type { GameProfile } from '../types/profile';
import type { UmuPreference } from '../types/settings';
import { type LaunchRequestInput, requestProfileLaunch } from '../utils/launch';

export function useProfileLaunchRequest(
  draft: GameProfile | null,
  steamClientInstallPath: string,
  profileName: string,
  umuDefault: UmuPreference
) {
  const input = useMemo<LaunchRequestInput | null>(
    () => (draft?.game.executable_path.trim() ? { draft, steamClientInstallPath, profileName, umuDefault } : null),
    [draft, steamClientInstallPath, profileName, umuDefault]
  );
  const [result, setResult] = useState<{
    input: LaunchRequestInput;
    request: LaunchRequest | null;
    error: string | null;
  } | null>(null);

  useEffect(() => {
    if (!input) return;
    let active = true;
    void requestProfileLaunch(input).then(
      (request) => {
        if (active) setResult({ input, request, error: null });
      },
      (error: unknown) => {
        if (active) setResult({ input, request: null, error: String(error) });
      }
    );
    return () => {
      active = false;
    };
  }, [input]);

  // A prior profile's response must never enable launch for the current draft.
  return result && result.input === input
    ? { request: result.request, error: result.error, loading: false }
    : { request: null, error: null, loading: input !== null };
}
