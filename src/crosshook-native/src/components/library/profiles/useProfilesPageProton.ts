import { useCallback, useEffect, useState } from 'react';
import { formatInvokeError } from '@/hooks/profile/formatInvokeError';
import { useProtonUp } from '@/hooks/useProtonUp';
import { callCommand } from '@/lib/ipc';
import type { ProtonInstallOption } from '@/types/proton';
import type { InstallRootDescriptor, ProtonUpSuggestion } from '@/types/protonup';

function sortProtonInstalls(installs: ProtonInstallOption[]): ProtonInstallOption[] {
  return [...installs].sort((left, right) => {
    if (left.is_official !== right.is_official) {
      return left.is_official ? -1 : 1;
    }

    return left.name.localeCompare(right.name) || left.path.localeCompare(right.path);
  });
}

interface UseProfilesPageProtonArgs {
  effectiveSteamClientInstallPath: string;
  gameName: string;
  selectedProfile: string;
}

export function useProfilesPageProton({
  effectiveSteamClientInstallPath,
  gameName,
  selectedProfile,
}: UseProfilesPageProtonArgs) {
  const [protonInstalls, setProtonInstalls] = useState<ProtonInstallOption[]>([]);
  const [protonInstallsError, setProtonInstallsError] = useState<string | null>(null);
  // Only the install wrappers are used here; the suggestion itself comes from
  // the backend's `protonup_suggest_for_game` command.
  const protonUp = useProtonUp();
  const { installRecommended } = protonUp;
  const [suggestion, setSuggestion] = useState<ProtonUpSuggestion | null>(null);
  const [suggestionDismissed, setSuggestionDismissed] = useState(false);
  const [suggestionInstallError, setSuggestionInstallError] = useState<string | null>(null);
  const [hasWritableInstallRoot, setHasWritableInstallRoot] = useState(false);

  const reloadProtonInstalls = useCallback(async () => {
    const installs = await callCommand<ProtonInstallOption[]>('list_proton_installs', {
      steamClientInstallPath:
        effectiveSteamClientInstallPath.trim().length > 0 ? effectiveSteamClientInstallPath : undefined,
    });
    setProtonInstalls(sortProtonInstalls(installs));
    setProtonInstallsError(null);
  }, [effectiveSteamClientInstallPath]);

  useEffect(() => {
    let active = true;

    async function loadProtonInstalls() {
      try {
        const installs = await callCommand<ProtonInstallOption[]>('list_proton_installs', {
          steamClientInstallPath:
            effectiveSteamClientInstallPath.trim().length > 0 ? effectiveSteamClientInstallPath : undefined,
        });

        if (!active) {
          return;
        }

        setProtonInstalls(sortProtonInstalls(installs));
        setProtonInstallsError(null);
      } catch (loadError) {
        if (!active) {
          return;
        }

        setProtonInstalls([]);
        setProtonInstallsError(formatInvokeError(loadError));
      }
    }

    void loadProtonInstalls();

    return () => {
      active = false;
    };
  }, [effectiveSteamClientInstallPath]);

  useEffect(() => {
    setSuggestionDismissed(false);
    setSuggestion(null);
    setSuggestionInstallError(null);

    const normalizedName = gameName.trim();
    if (!normalizedName || !selectedProfile) {
      return;
    }

    const steamClientInstallPath = effectiveSteamClientInstallPath.trim();
    let active = true;

    // One backend call: the community row lookup and the runtime comparison
    // both live in crosshook-app, so Classic and the native UI share them.
    async function fetchSuggestion() {
      try {
        const result = await callCommand<ProtonUpSuggestion>('protonup_suggest_for_game', {
          gameName: normalizedName,
          steamClientInstallPath: steamClientInstallPath.length > 0 ? steamClientInstallPath : undefined,
        });
        if (active) {
          setSuggestion(result);
        }
      } catch {
        // Advisory-only: silently ignore errors; no suggestion shown on failure
      }
    }

    void fetchSuggestion();

    return () => {
      active = false;
    };
  }, [effectiveSteamClientInstallPath, gameName, selectedProfile]);

  // The suggestion install goes to the backend's default trusted root, so the
  // button only needs a writable one; no Steam path is involved. Roots are
  // listed only while a suggestion is installable, once per recommended version.
  const installableVersion = suggestion?.status === 'missing' ? suggestion.recommended_version : undefined;
  useEffect(() => {
    if (!installableVersion) {
      setHasWritableInstallRoot(false);
      return;
    }

    let active = true;

    async function loadInstallRoots() {
      try {
        const roots = await callCommand<InstallRootDescriptor[]>('protonup_resolve_install_roots');
        if (active) setHasWritableInstallRoot(roots.some((root) => root.writable));
      } catch {
        // No listing means no known writable root: keep the install disabled.
        if (active) setHasWritableInstallRoot(false);
      }
    }

    void loadInstallRoots();

    return () => {
      active = false;
    };
  }, [installableVersion]);

  const handleInstallSuggestedVersion = useCallback(async () => {
    if (!suggestion?.recommended_version) {
      return;
    }

    const recommendedVersion = suggestion.recommended_version;
    setSuggestionInstallError(null);

    // The backend resolves the provider and installs into its default trusted root.
    const result = await installRecommended(recommendedVersion);
    if (!result.success) {
      setSuggestionInstallError(result.error_message ?? result.error_kind ?? 'Install failed');
      return;
    }

    await reloadProtonInstalls();
    setSuggestionDismissed(true);
  }, [installRecommended, reloadProtonInstalls, suggestion]);

  return {
    handleInstallSuggestedVersion,
    hasWritableInstallRoot,
    protonInstalls,
    protonInstallsError,
    protonUp,
    suggestion,
    suggestionDismissed,
    suggestionInstallError,
    setSuggestionDismissed,
  };
}
