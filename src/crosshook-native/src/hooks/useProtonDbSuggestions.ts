import { useCallback, useEffect, useRef, useState } from 'react';
import { formatInvokeError } from '@/hooks/profile/formatInvokeError';
import { callCommand } from '@/lib/ipc';
import type {
  AcceptSuggestionRequest,
  AcceptSuggestionResult,
  ProtonDbSuggestionSet,
  SuggestionAcceptance,
} from '../types/protondb';

interface UseProtonDbSuggestionsResult {
  suggestionSet: ProtonDbSuggestionSet | null;
  loading: boolean;
  error: string | null;
  acceptSuggestion: (acceptance: SuggestionAcceptance) => Promise<AcceptSuggestionResult>;
  dismissSuggestion: (suggestionKey: string) => void;
  refresh: () => Promise<void>;
}

export function useProtonDbSuggestions(appId: string, profileName: string): UseProtonDbSuggestionsResult {
  const [suggestionSet, setSuggestionSet] = useState<ProtonDbSuggestionSet | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const requestIdRef = useRef(0);
  // Latest inputs, read after an accept resolves so its follow-up refetch
  // never runs (and bumps `requestIdRef`) for a profile that is no longer
  // selected.
  const latestAppIdRef = useRef(appId);
  latestAppIdRef.current = appId;
  const latestProfileNameRef = useRef(profileName);
  latestProfileNameRef.current = profileName;

  const fetchSuggestions = useCallback(
    async (forceRefresh = false) => {
      if (!appId || !profileName.trim()) {
        setSuggestionSet(null);
        setLoading(false);
        setError(null);
        return;
      }

      const id = ++requestIdRef.current;
      setLoading(true);
      setError(null);

      try {
        const result = await callCommand<ProtonDbSuggestionSet>('protondb_get_suggestions', {
          appId,
          profileName,
          forceRefresh,
        });

        if (requestIdRef.current !== id) {
          return;
        }

        setSuggestionSet(result);
      } catch (err) {
        if (requestIdRef.current !== id) {
          return;
        }

        setError(formatInvokeError(err));
        setSuggestionSet(null);
      } finally {
        if (requestIdRef.current === id) {
          setLoading(false);
        }
      }
    },
    [appId, profileName]
  );
  const latestFetchSuggestionsRef = useRef(fetchSuggestions);
  latestFetchSuggestionsRef.current = fetchSuggestions;

  useEffect(() => {
    if (!appId || !profileName.trim()) {
      requestIdRef.current += 1;
      setSuggestionSet(null);
      setLoading(false);
      setError(null);
      return;
    }

    void fetchSuggestions(false);
  }, [appId, profileName, fetchSuggestions]);

  const acceptSuggestion = useCallback(
    async (acceptance: SuggestionAcceptance): Promise<AcceptSuggestionResult> => {
      if (!profileName.trim()) {
        throw new Error('Save the profile before accepting ProtonDB suggestions.');
      }
      const request: AcceptSuggestionRequest = { ...acceptance, profileName };
      const result = await callCommand<AcceptSuggestionResult>('protondb_accept_suggestion', {
        request,
      });
      if (latestAppIdRef.current === appId && latestProfileNameRef.current === profileName) {
        void latestFetchSuggestionsRef.current(false);
      }
      return result;
    },
    [appId, profileName]
  );

  const dismissSuggestion = useCallback(
    (suggestionKey: string): void => {
      callCommand('protondb_dismiss_suggestion', { profileName, appId, suggestionKey }).catch((err) => {
        console.warn('[protondb] dismiss failed', { profileName, appId, suggestionKey }, err);
      });

      setSuggestionSet((prev) => {
        if (!prev) return prev;
        return {
          ...prev,
          catalogSuggestions: prev.catalogSuggestions.filter((s) => s.catalogEntryId !== suggestionKey),
          envVarSuggestions: prev.envVarSuggestions.filter((s) => s.key !== suggestionKey),
          launchOptionSuggestions: prev.launchOptionSuggestions.filter((s) => s.rawText !== suggestionKey),
        };
      });
    },
    [profileName, appId]
  );

  const refresh = useCallback(async (): Promise<void> => {
    await fetchSuggestions(true);
  }, [fetchSuggestions]);

  return {
    suggestionSet,
    loading,
    error,
    acceptSuggestion,
    dismissSuggestion,
    refresh,
  };
}
