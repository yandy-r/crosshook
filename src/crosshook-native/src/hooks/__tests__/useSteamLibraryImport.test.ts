import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { SteamLibraryImportResult, SteamLibraryScanResult } from '../../types/steam-library';
import { useSteamLibraryImport } from '../useSteamLibraryImport';

const callCommandMock = vi.fn();

vi.mock('@/lib/ipc', () => ({
  callCommand: (name: string, args?: unknown) => callCommandMock(name, args),
}));

const scanResult: SteamLibraryScanResult = { games: [], skipped: [], diagnostics: ['Steam root missing'] };
const importResult: SteamLibraryImportResult = {
  imported: [{ app_id: '1', profile_name: 'one' }],
  skipped: [],
  failed: [],
};

describe('useSteamLibraryImport', () => {
  beforeEach(() => {
    callCommandMock.mockReset();
  });

  it('scans with the steam path and returns the result', async () => {
    callCommandMock.mockResolvedValue(scanResult);
    const { result } = renderHook(() => useSteamLibraryImport());

    let scanned: SteamLibraryScanResult | null = null;
    await act(async () => {
      scanned = await result.current.scan('/home/user/.steam/steam');
    });

    expect(scanned).toBe(scanResult);
    expect(callCommandMock).toHaveBeenCalledWith('steam_library_scan', {
      steamClientInstallPath: '/home/user/.steam/steam',
    });
    expect(result.current.scanning).toBe(false);
    expect(result.current.error).toBeNull();
  });

  it('passes null for an empty steam path', async () => {
    callCommandMock.mockResolvedValue(scanResult);
    const { result } = renderHook(() => useSteamLibraryImport());

    await act(async () => {
      await result.current.scan('   ');
    });
    expect(callCommandMock).toHaveBeenCalledWith('steam_library_scan', { steamClientInstallPath: null });
  });

  it('reports scanning while the scan is in flight', async () => {
    let resolveScan: (value: SteamLibraryScanResult) => void = () => undefined;
    callCommandMock.mockReturnValue(
      new Promise<SteamLibraryScanResult>((resolve) => {
        resolveScan = resolve;
      })
    );
    const { result } = renderHook(() => useSteamLibraryImport());

    let pending: Promise<SteamLibraryScanResult | null> = Promise.resolve(null);
    act(() => {
      pending = result.current.scan(null);
    });
    expect(result.current.scanning).toBe(true);

    await act(async () => {
      resolveScan(scanResult);
      await pending;
    });
    expect(result.current.scanning).toBe(false);
  });

  it('surfaces scan failures through error and resolves null', async () => {
    callCommandMock.mockRejectedValue(new Error('scan exploded'));
    const { result } = renderHook(() => useSteamLibraryImport());

    let scanned: SteamLibraryScanResult | null = scanResult;
    await act(async () => {
      scanned = await result.current.scan(null);
    });

    expect(scanned).toBeNull();
    expect(result.current.error).toBe('scan exploded');

    act(() => result.current.reset());
    expect(result.current.error).toBeNull();
  });

  it('imports the selected app ids and returns the result', async () => {
    callCommandMock.mockResolvedValue(importResult);
    const { result } = renderHook(() => useSteamLibraryImport());

    let imported: SteamLibraryImportResult | null = null;
    await act(async () => {
      imported = await result.current.importApps(['1', '2'], '/steam');
    });

    expect(imported).toBe(importResult);
    expect(callCommandMock).toHaveBeenCalledWith('steam_library_import', {
      appIds: ['1', '2'],
      steamClientInstallPath: '/steam',
    });
    expect(result.current.importing).toBe(false);
  });

  it('surfaces import failures through error and resolves null', async () => {
    callCommandMock.mockRejectedValue('import exploded');
    const { result } = renderHook(() => useSteamLibraryImport());

    let imported: SteamLibraryImportResult | null = importResult;
    await act(async () => {
      imported = await result.current.importApps(['1'], null);
    });

    expect(imported).toBeNull();
    expect(result.current.error).toBe('import exploded');
  });

  describe('superseded requests', () => {
    function deferred<T>() {
      let resolve: (value: T) => void = () => undefined;
      let reject: (reason: unknown) => void = () => undefined;
      const promise = new Promise<T>((res, rej) => {
        resolve = res;
        reject = rej;
      });
      return { promise, resolve, reject };
    }

    it('lets only the latest scan write scanning and error', async () => {
      const first = deferred<SteamLibraryScanResult>();
      const second = deferred<SteamLibraryScanResult>();
      callCommandMock.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
      const { result } = renderHook(() => useSteamLibraryImport());

      let firstScan: Promise<SteamLibraryScanResult | null> = Promise.resolve(null);
      let secondScan: Promise<SteamLibraryScanResult | null> = Promise.resolve(null);
      act(() => {
        firstScan = result.current.scan(null);
      });
      act(() => {
        secondScan = result.current.scan(null);
      });

      await act(async () => {
        first.reject(new Error('stale failure'));
        await firstScan;
      });
      expect(result.current.scanning).toBe(true);
      expect(result.current.error).toBeNull();

      await act(async () => {
        second.resolve(scanResult);
        await secondScan;
      });
      expect(result.current.scanning).toBe(false);
    });

    it('reset invalidates in-flight requests', async () => {
      const pending = deferred<SteamLibraryImportResult>();
      callCommandMock.mockReturnValue(pending.promise);
      const { result } = renderHook(() => useSteamLibraryImport());

      let request: Promise<SteamLibraryImportResult | null> = Promise.resolve(null);
      act(() => {
        request = result.current.importApps(['1'], null);
      });
      expect(result.current.importing).toBe(true);

      act(() => result.current.reset());
      expect(result.current.importing).toBe(false);

      await act(async () => {
        pending.reject(new Error('late failure'));
        await request;
      });
      expect(result.current.error).toBeNull();
      expect(result.current.importing).toBe(false);
    });
  });
});
