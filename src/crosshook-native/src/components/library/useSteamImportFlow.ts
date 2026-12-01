import { useCallback, useEffect, useRef, useState } from 'react';
import { usePreferencesContext } from '@/context/PreferencesContext';
import { useProfileContext } from '@/context/ProfileContext';
import { useSteamLibraryImport } from '@/hooks/useSteamLibraryImport';
import type { SteamLibraryImportResult, SteamLibraryScanResult } from '@/types/steam-library';

/**
 * Open/scan/import state for the Library page's "Import from Steam" dialog.
 * Opening the dialog starts a scan immediately; the dialog renders the
 * scanning, review, and summary phases from this state.
 *
 * Imports emit `profiles-changed`, which the profile context and library
 * summaries already listen to, so no manual refresh is needed here.
 *
 * Closing restores focus to the control that opened the dialog, or to the
 * toolbar button (`importButtonRef`) when that control is gone, for example an
 * empty-state button that unmounted once the library had profiles.
 */
export function useSteamImportFlow() {
  const { defaultSteamClientInstallPath } = usePreferencesContext();
  const { steamClientInstallPath } = useProfileContext();
  const { scanning, importing, error, reset, scan, importApps } = useSteamLibraryImport();
  const [open, setOpen] = useState(false);
  const [scanResult, setScanResult] = useState<SteamLibraryScanResult | null>(null);
  const [importResult, setImportResult] = useState<SteamLibraryImportResult | null>(null);
  // Bumped on every open/close so a scan that resolves after the dialog was dismissed is dropped.
  const sessionRef = useRef(0);
  // Session of the import in flight, if any; a second import for the same session is ignored.
  const importingSessionRef = useRef<number | null>(null);
  const restoreFocusRef = useRef<HTMLElement | null>(null);
  const restoreFocusPendingRef = useRef(false);
  const importButtonRef = useRef<HTMLButtonElement | null>(null);

  const effectiveSteamPath = defaultSteamClientInstallPath || steamClientInstallPath || null;

  const openImport = useCallback(
    async (restoreFocusTo?: HTMLElement | null) => {
      const session = ++sessionRef.current;
      restoreFocusRef.current = restoreFocusTo ?? null;
      setOpen(true);
      setScanResult(null);
      setImportResult(null);
      const result = await scan(effectiveSteamPath);
      if (session === sessionRef.current) {
        setScanResult(result);
      }
    },
    [effectiveSteamPath, scan]
  );

  const importSelected = useCallback(
    async (appIds: string[]) => {
      const session = sessionRef.current;
      if (importingSessionRef.current === session) {
        return;
      }
      importingSessionRef.current = session;
      try {
        const result = await importApps(appIds, effectiveSteamPath);
        if (result && session === sessionRef.current) {
          setImportResult(result);
        }
      } finally {
        if (importingSessionRef.current === session) {
          importingSessionRef.current = null;
        }
      }
    },
    [effectiveSteamPath, importApps]
  );

  const close = useCallback(() => {
    sessionRef.current += 1;
    restoreFocusPendingRef.current = true;
    setOpen(false);
    setScanResult(null);
    setImportResult(null);
    reset();
  }, [reset]);

  // Runs after the dialog unmounts and the page is no longer inert.
  useEffect(() => {
    if (open || !restoreFocusPendingRef.current) {
      return;
    }
    restoreFocusPendingRef.current = false;
    const origin = restoreFocusRef.current;
    restoreFocusRef.current = null;
    (origin?.isConnected ? origin : importButtonRef.current)?.focus();
  }, [open]);

  return {
    open,
    scanning,
    importing,
    error,
    scanResult,
    importResult,
    importButtonRef,
    openImport,
    importSelected,
    close,
  };
}
