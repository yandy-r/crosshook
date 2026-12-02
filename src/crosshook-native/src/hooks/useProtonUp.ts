import { useCallback, useEffect, useRef, useState } from 'react';
import { formatInvokeError } from '@/hooks/profile/formatInvokeError';
import { callCommand } from '@/lib/ipc';
import type {
  ProtonUpAvailableVersion,
  ProtonUpCacheMeta,
  ProtonUpCatalogResponse,
  ProtonUpInstallRequest,
  ProtonUpInstallResult,
  ProtonUpProvider,
} from '../types/protonup';

interface UseProtonUpOptions {
  /** Auto-fetch catalog on mount. Defaults to false. */
  autoFetchCatalog?: boolean;
  /**
   * Steam client install path override. Accepted for callers that still pass
   * it; the hook itself no longer reads it (the game suggestion moved to the
   * backend's `protonup_suggest_for_game`).
   */
  steamClientInstallPath?: string;
  /** Which provider catalog to list (GE-Proton vs Proton-CachyOS). Defaults to `ge-proton`. */
  catalogProvider?: ProtonUpProvider;
}

interface UseProtonUpResult {
  /** Available versions from catalog. */
  versions: ProtonUpAvailableVersion[];
  /** Cache metadata (stale/offline/timestamps). */
  cacheMeta: ProtonUpCacheMeta | null;
  /** Whether catalog is currently loading. */
  catalogLoading: boolean;
  /** Catalog fetch error message. */
  catalogError: string | null;
  /** Refresh the catalog (force fetch from network). */
  refreshCatalog: () => void;
  /** Install a specific version. Returns the install result. */
  installVersion: (request: ProtonUpInstallRequest) => Promise<ProtonUpInstallResult>;
  /**
   * Install a community-recommended version (for example a suggestion's
   * `recommended_version`). The backend resolves the provider (the first
   * catalog listing the version) and installs into its default trusted root.
   */
  installRecommended: (version: string) => Promise<ProtonUpInstallResult>;
  /** Whether an install is currently in progress. */
  installing: boolean;
}

function normalizeError(error: unknown): string {
  return formatInvokeError(error);
}

export function useProtonUp(options: UseProtonUpOptions = {}): UseProtonUpResult {
  const [versions, setVersions] = useState<ProtonUpAvailableVersion[]>([]);
  const [cacheMeta, setCacheMeta] = useState<ProtonUpCacheMeta | null>(null);
  const [catalogLoading, setCatalogLoading] = useState(false);
  const [catalogError, setCatalogError] = useState<string | null>(null);
  const [installing, setInstalling] = useState(false);
  const [fetchVersion, setFetchVersion] = useState(0);
  // One-shot refresh intent: only the fetch triggered by `refreshCatalog`
  // bypasses the cache. Cleared once that fetch succeeds; kept when the fetch
  // is superseded by an effect rerun so the replacement fetch still forces.
  const pendingForceRefreshRef = useRef(false);

  const autoFetchCatalog = options.autoFetchCatalog ?? false;
  const catalogProvider = options.catalogProvider ?? 'ge-proton';

  useEffect(() => {
    if (!autoFetchCatalog && fetchVersion === 0) {
      return;
    }

    let active = true;
    setCatalogLoading(true);

    async function fetchCatalog() {
      const forceRefresh = pendingForceRefreshRef.current;
      try {
        const response = await callCommand<ProtonUpCatalogResponse>('protonup_list_available_versions', {
          provider: catalogProvider,
          forceRefresh,
        });

        if (!active) {
          return;
        }

        if (forceRefresh) {
          pendingForceRefreshRef.current = false;
        }
        setVersions(response.versions);
        setCacheMeta(response.cache);
        setCatalogError(null);
      } catch (error) {
        if (!active) {
          return;
        }

        setVersions([]);
        setCacheMeta(null);
        setCatalogError(normalizeError(error));
      } finally {
        if (active) {
          setCatalogLoading(false);
        }
      }
    }

    void fetchCatalog();

    return () => {
      active = false;
    };
  }, [autoFetchCatalog, catalogProvider, fetchVersion]);

  const refreshCatalog = useCallback(() => {
    pendingForceRefreshRef.current = true;
    setFetchVersion((current) => current + 1);
  }, []);

  /** Both install commands share one `installing` flag and failure envelope. */
  const runInstall = useCallback(
    async (
      command: 'protonup_install_version' | 'protonup_install_recommended',
      args: Record<string, unknown>
    ): Promise<ProtonUpInstallResult> => {
      setInstalling(true);
      try {
        return await callCommand<ProtonUpInstallResult>(command, args);
      } catch (error) {
        return {
          success: false,
          error_kind: 'unknown',
          error_message: normalizeError(error),
        };
      } finally {
        setInstalling(false);
      }
    },
    []
  );

  const installVersion = useCallback(
    (request: ProtonUpInstallRequest): Promise<ProtonUpInstallResult> =>
      runInstall('protonup_install_version', { request }),
    [runInstall]
  );

  const installRecommended = useCallback(
    (version: string): Promise<ProtonUpInstallResult> => runInstall('protonup_install_recommended', { version }),
    [runInstall]
  );

  return {
    versions,
    cacheMeta,
    catalogLoading,
    catalogError,
    refreshCatalog,
    installVersion,
    installRecommended,
    installing,
  };
}

export default useProtonUp;
