import { useCallback, useRef, useState } from 'react';
import { formatInvokeError } from '@/hooks/profile/formatInvokeError';
import { callCommand } from '@/lib/ipc';
import type { SteamLibraryImportResult, SteamLibraryScanResult } from '../types/steam-library';

/** Empty or whitespace-only paths mean "let the backend discover Steam". */
function normalizeSteamPath(steamClientInstallPath: string | null): string | null {
  const trimmed = steamClientInstallPath?.trim();
  return trimmed ? trimmed : null;
}

/**
 * Wraps `steam_library_scan` and `steam_library_import`. Both calls resolve to
 * `null` on failure and expose the IPC error text through `error`.
 *
 * Only the latest scan and the latest import may write `scanning`,
 * `importing` and `error`; a superseded call still resolves with its own
 * result but leaves the shared state alone. `reset` supersedes every in-flight
 * call and clears the state.
 */
export function useSteamLibraryImport() {
  const [scanning, setScanning] = useState(false);
  const [importing, setImporting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const scanRequestRef = useRef(0);
  const importRequestRef = useRef(0);

  const reset = useCallback(() => {
    scanRequestRef.current += 1;
    importRequestRef.current += 1;
    setScanning(false);
    setImporting(false);
    setError(null);
  }, []);

  const scan = useCallback(async (steamClientInstallPath: string | null): Promise<SteamLibraryScanResult | null> => {
    const requestId = ++scanRequestRef.current;
    const isCurrent = () => requestId === scanRequestRef.current;
    setScanning(true);
    setError(null);
    try {
      return await callCommand<SteamLibraryScanResult>('steam_library_scan', {
        steamClientInstallPath: normalizeSteamPath(steamClientInstallPath),
      });
    } catch (err) {
      if (isCurrent()) {
        setError(formatInvokeError(err));
      }
      return null;
    } finally {
      if (isCurrent()) {
        setScanning(false);
      }
    }
  }, []);

  const importApps = useCallback(
    async (appIds: string[], steamClientInstallPath: string | null): Promise<SteamLibraryImportResult | null> => {
      const requestId = ++importRequestRef.current;
      const isCurrent = () => requestId === importRequestRef.current;
      setImporting(true);
      setError(null);
      try {
        return await callCommand<SteamLibraryImportResult>('steam_library_import', {
          appIds,
          steamClientInstallPath: normalizeSteamPath(steamClientInstallPath),
        });
      } catch (err) {
        if (isCurrent()) {
          setError(formatInvokeError(err));
        }
        return null;
      } finally {
        if (isCurrent()) {
          setImporting(false);
        }
      }
    },
    []
  );

  return { scanning, importing, error, reset, scan, importApps };
}
