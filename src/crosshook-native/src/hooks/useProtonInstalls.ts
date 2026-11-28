import { useCallback, useEffect, useState } from 'react';
import { formatInvokeError } from '@/hooks/profile/formatInvokeError';
import { callCommand } from '@/lib/ipc';
import type { ProtonInstallOption } from '../types/proton';

interface UseProtonInstallsOptions {
  steamClientInstallPath?: string;
}

interface UseProtonInstallsResult {
  installs: ProtonInstallOption[];
  error: string | null;
  reload: () => void;
}

function normalizeLoadError(loadError: unknown): string {
  return formatInvokeError(loadError);
}

function sortProtonInstalls(installs: ProtonInstallOption[]): ProtonInstallOption[] {
  return [...installs].sort((left, right) => {
    if (left.is_official !== right.is_official) {
      return left.is_official ? -1 : 1;
    }

    return left.name.localeCompare(right.name) || left.path.localeCompare(right.path);
  });
}

export function useProtonInstalls(options: UseProtonInstallsOptions = {}): UseProtonInstallsResult {
  const [installs, setInstalls] = useState<ProtonInstallOption[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [reloadVersion, setReloadVersion] = useState(0);
  const steamClientInstallPath = options.steamClientInstallPath?.trim() ?? '';

  const reload = useCallback(() => {
    setReloadVersion((current) => current + 1);
  }, []);

  // `reloadVersion` is a pure trigger: not referenced inside the effect
  // body, but calling `reload()` bumps it to re-run the fetch. Without it
  // in the deps, `reload()` mutates state silently and the installed list
  // stays stale after a new install completes.
  // biome-ignore lint/correctness/useExhaustiveDependencies: trigger-only dep
  useEffect(() => {
    let active = true;

    async function loadProtonInstalls() {
      try {
        const resolvedInstalls = await callCommand<ProtonInstallOption[]>('list_proton_installs', {
          steamClientInstallPath: steamClientInstallPath.length > 0 ? steamClientInstallPath : undefined,
        });

        if (!active) {
          return;
        }

        setInstalls(sortProtonInstalls(resolvedInstalls));
        setError(null);
      } catch (loadError) {
        if (!active) {
          return;
        }

        setInstalls([]);
        setError(normalizeLoadError(loadError));
      }
    }

    void loadProtonInstalls();

    return () => {
      active = false;
    };
  }, [steamClientInstallPath, reloadVersion]);

  return {
    installs,
    error,
    reload,
  };
}

export default useProtonInstalls;
