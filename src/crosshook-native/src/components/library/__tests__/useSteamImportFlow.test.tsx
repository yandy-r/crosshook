import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { SteamLibraryImportResult, SteamLibraryScanResult } from '../../../types/steam-library';
import { useSteamImportFlow } from '../useSteamImportFlow';

const callCommandMock = vi.fn();
const preferences = { defaultSteamClientInstallPath: '' };
const profileContext = { steamClientInstallPath: '' };

vi.mock('@/lib/ipc', () => ({
  callCommand: (name: string, args?: unknown) => callCommandMock(name, args),
}));
vi.mock('@/context/PreferencesContext', () => ({ usePreferencesContext: () => preferences }));
vi.mock('@/context/ProfileContext', () => ({ useProfileContext: () => profileContext }));

const scanResult: SteamLibraryScanResult = { games: [], skipped: [], diagnostics: [] };
const importResult: SteamLibraryImportResult = {
  imported: [{ app_id: '1', profile_name: 'one' }],
  skipped: [],
  failed: [],
};

describe('useSteamImportFlow', () => {
  beforeEach(() => {
    callCommandMock.mockReset();
    preferences.defaultSteamClientInstallPath = '';
    profileContext.steamClientInstallPath = '';
  });

  it('opens, scans with the preference path, imports, and closes', async () => {
    preferences.defaultSteamClientInstallPath = '/pref/steam';
    profileContext.steamClientInstallPath = '/profile/steam';
    callCommandMock.mockResolvedValueOnce(scanResult).mockResolvedValueOnce(importResult);
    const { result } = renderHook(() => useSteamImportFlow());

    await act(async () => {
      await result.current.openImport();
    });
    expect(result.current.open).toBe(true);
    expect(result.current.scanResult).toBe(scanResult);
    expect(callCommandMock).toHaveBeenCalledWith('steam_library_scan', { steamClientInstallPath: '/pref/steam' });

    await act(async () => {
      await result.current.importSelected(['1']);
    });
    expect(result.current.importResult).toBe(importResult);
    expect(callCommandMock).toHaveBeenCalledWith('steam_library_import', {
      appIds: ['1'],
      steamClientInstallPath: '/pref/steam',
    });

    act(() => result.current.close());
    expect(result.current.open).toBe(false);
    expect(result.current.scanResult).toBeNull();
    expect(result.current.importResult).toBeNull();
  });

  it('falls back to the profile steam path, then to null', async () => {
    callCommandMock.mockResolvedValue(scanResult);
    profileContext.steamClientInstallPath = '/profile/steam';
    const { result, rerender } = renderHook(() => useSteamImportFlow());

    await act(async () => {
      await result.current.openImport();
    });
    expect(callCommandMock).toHaveBeenLastCalledWith('steam_library_scan', {
      steamClientInstallPath: '/profile/steam',
    });

    profileContext.steamClientInstallPath = '';
    rerender();
    await act(async () => {
      await result.current.openImport();
    });
    expect(callCommandMock).toHaveBeenLastCalledWith('steam_library_scan', { steamClientInstallPath: null });
  });

  it('keeps the dialog open with an error when the scan fails', async () => {
    callCommandMock.mockRejectedValue(new Error('scan failed'));
    const { result } = renderHook(() => useSteamImportFlow());

    await act(async () => {
      await result.current.openImport();
    });
    expect(result.current.open).toBe(true);
    expect(result.current.scanResult).toBeNull();
    expect(result.current.error).toBe('scan failed');
  });

  it('drops a scan that resolves after the dialog was closed', async () => {
    let resolveScan: (value: SteamLibraryScanResult) => void = () => undefined;
    callCommandMock.mockReturnValue(
      new Promise<SteamLibraryScanResult>((resolve) => {
        resolveScan = resolve;
      })
    );
    const { result } = renderHook(() => useSteamImportFlow());

    let pending: Promise<void> = Promise.resolve();
    act(() => {
      pending = result.current.openImport();
    });
    act(() => result.current.close());
    await act(async () => {
      resolveScan(scanResult);
      await pending;
    });

    expect(result.current.open).toBe(false);
    expect(result.current.scanResult).toBeNull();
  });

  it('keeps scanning and drops stale results when a superseded scan settles after reopen', async () => {
    const settle: Array<{ resolve: (v: SteamLibraryScanResult) => void; reject: (e: unknown) => void }> = [];
    callCommandMock.mockImplementation(
      () =>
        new Promise<SteamLibraryScanResult>((resolve, reject) => {
          settle.push({ resolve, reject });
        })
    );

    for (const outcome of ['reject', 'resolve'] as const) {
      settle.length = 0;
      const { result, unmount } = renderHook(() => useSteamImportFlow());

      let firstOpen: Promise<void> = Promise.resolve();
      act(() => {
        firstOpen = result.current.openImport();
      });
      act(() => result.current.close());
      act(() => {
        void result.current.openImport();
      });
      expect(result.current.scanning).toBe(true);

      await act(async () => {
        if (outcome === 'reject') {
          settle[0].reject(new Error('stale failure'));
        } else {
          settle[0].resolve({ games: [], skipped: [], diagnostics: ['stale'] });
        }
        await firstOpen;
      });

      expect(result.current.open).toBe(true);
      expect(result.current.scanning).toBe(true);
      expect(result.current.error).toBeNull();
      expect(result.current.scanResult).toBeNull();
      unmount();
    }
  });

  it('sends one import request when Import is triggered twice while one is pending', async () => {
    let resolveImport: (value: SteamLibraryImportResult) => void = () => undefined;
    callCommandMock.mockImplementation((name: string) => {
      if (name === 'steam_library_scan') return Promise.resolve(scanResult);
      return new Promise<SteamLibraryImportResult>((resolve) => {
        resolveImport = resolve;
      });
    });
    const { result } = renderHook(() => useSteamImportFlow());
    await act(async () => {
      await result.current.openImport();
    });

    let first: Promise<void> = Promise.resolve();
    let second: Promise<void> = Promise.resolve();
    act(() => {
      first = result.current.importSelected(['1']);
      second = result.current.importSelected(['1']);
    });
    await act(async () => {
      resolveImport(importResult);
      await Promise.all([first, second]);
    });

    expect(callCommandMock.mock.calls.filter(([name]) => name === 'steam_library_import')).toHaveLength(1);
    expect(result.current.importResult).toBe(importResult);
  });

  describe('focus restoration', () => {
    function makeButton(label: string): HTMLButtonElement {
      const button = document.createElement('button');
      button.textContent = label;
      document.body.appendChild(button);
      return button;
    }

    beforeEach(() => {
      callCommandMock.mockResolvedValue(scanResult);
    });

    it('returns focus to the control that opened the dialog', async () => {
      const toolbarButton = makeButton('toolbar');
      const opener = makeButton('opener');
      const { result } = renderHook(() => useSteamImportFlow());
      result.current.importButtonRef.current = toolbarButton;

      await act(async () => {
        await result.current.openImport(opener);
      });
      act(() => result.current.close());

      expect(opener).toHaveFocus();
      toolbarButton.remove();
      opener.remove();
    });

    it('falls back to the toolbar button when the opener unmounted', async () => {
      const toolbarButton = makeButton('toolbar');
      const emptyStateButton = makeButton('empty-state');
      const { result } = renderHook(() => useSteamImportFlow());
      result.current.importButtonRef.current = toolbarButton;

      await act(async () => {
        await result.current.openImport(emptyStateButton);
      });
      emptyStateButton.remove();
      act(() => result.current.close());

      expect(toolbarButton).toHaveFocus();
      toolbarButton.remove();
    });
  });
});
