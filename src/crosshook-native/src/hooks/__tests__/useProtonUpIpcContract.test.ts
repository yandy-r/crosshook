import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ProtonUpInstallResult } from '../../../types/protonup';
import { useProtonUp } from '../useProtonUp';

// Tauri v2 maps the Rust `force_refresh: Option<bool>` param to the top-level
// invoke key `forceRefresh`. A snake_case key is dropped, so the param is
// always None and a forced catalog refresh never happens.
const callCommandMock = vi.fn();
vi.mock('@/lib/ipc', () => ({
  callCommand: (name: string, args?: unknown) => callCommandMock(name, args),
}));

const EMPTY_CATALOG = { versions: [], cache: { stale: false, offline: false } };
const INSTALLED: ProtonUpInstallResult = { success: true, installed_path: '/compat/GE-Proton9-1' };

function listVersionsCalls(): Record<string, unknown>[] {
  return callCommandMock.mock.calls
    .filter(([name]) => name === 'protonup_list_available_versions')
    .map(([, args]) => args as Record<string, unknown>);
}

function commandNames(): string[] {
  return callCommandMock.mock.calls.map(([name]) => name);
}

describe('useProtonUp IPC contract', () => {
  beforeEach(() => {
    callCommandMock.mockReset();
    callCommandMock.mockResolvedValue(EMPTY_CATALOG);
  });

  it('sends forceRefresh=false on the initial fetch and forceRefresh=true after refreshCatalog', async () => {
    const { result } = renderHook(() => useProtonUp({ autoFetchCatalog: true, catalogProvider: 'ge-proton' }));

    await waitFor(() => expect(listVersionsCalls()).toHaveLength(1));
    expect(listVersionsCalls()[0]).toEqual({ provider: 'ge-proton', forceRefresh: false });

    act(() => {
      result.current.refreshCatalog();
    });

    await waitFor(() => expect(listVersionsCalls()).toHaveLength(2));
    const refreshArgs = listVersionsCalls()[1];
    expect(refreshArgs).toHaveProperty('forceRefresh', true);
    expect(refreshArgs).not.toHaveProperty('force_refresh');
  });

  it('forces only the refresh fetch: a later provider change reads the cache again', async () => {
    const { result, rerender } = renderHook(
      ({ provider }: { provider: 'ge-proton' | 'proton-cachyos' }) =>
        useProtonUp({ autoFetchCatalog: true, catalogProvider: provider }),
      { initialProps: { provider: 'ge-proton' } }
    );

    await waitFor(() => expect(listVersionsCalls()).toHaveLength(1));

    act(() => {
      result.current.refreshCatalog();
    });

    await waitFor(() => expect(listVersionsCalls()).toHaveLength(2));
    expect(listVersionsCalls()[1]).toEqual({ provider: 'ge-proton', forceRefresh: true });
    await waitFor(() => expect(result.current.catalogLoading).toBe(false));

    rerender({ provider: 'proton-cachyos' });

    await waitFor(() => expect(listVersionsCalls()).toHaveLength(3));
    expect(listVersionsCalls()[2]).toEqual({ provider: 'proton-cachyos', forceRefresh: false });
  });

  it('keeps the refresh intent when the forced fetch is superseded before it resolves', async () => {
    const { result, rerender } = renderHook(
      ({ provider }: { provider: 'ge-proton' | 'proton-cachyos' }) =>
        useProtonUp({ autoFetchCatalog: true, catalogProvider: provider }),
      { initialProps: { provider: 'ge-proton' } }
    );

    await waitFor(() => expect(listVersionsCalls()).toHaveLength(1));

    const refreshGate = Promise.withResolvers<typeof EMPTY_CATALOG>();
    callCommandMock.mockReturnValueOnce(refreshGate.promise);
    act(() => {
      result.current.refreshCatalog();
    });
    await waitFor(() => expect(listVersionsCalls()).toHaveLength(2));

    rerender({ provider: 'proton-cachyos' });

    await waitFor(() => expect(listVersionsCalls()).toHaveLength(3));
    expect(listVersionsCalls()[2]).toEqual({ provider: 'proton-cachyos', forceRefresh: true });
    await act(async () => {
      refreshGate.resolve(EMPTY_CATALOG);
      await refreshGate.promise;
    });
  });
});

describe('installRecommended IPC contract', () => {
  beforeEach(() => {
    callCommandMock.mockReset();
    callCommandMock.mockResolvedValue(INSTALLED);
  });

  it('sends only the version: no provider scan and no request envelope', async () => {
    const { result } = renderHook(() => useProtonUp());

    await act(async () => {
      await result.current.installRecommended('GE-Proton9-1');
    });

    expect(callCommandMock.mock.calls).toEqual([['protonup_install_recommended', { version: 'GE-Proton9-1' }]]);
    expect(commandNames()).not.toContain('protonup_list_available_versions');
    expect(commandNames()).not.toContain('protonup_install_version');
  });

  it('keeps installVersion on its request envelope', async () => {
    const { result } = renderHook(() => useProtonUp());
    const request = { provider: 'ge-proton', version: 'GE-Proton9-1', target_root: '' };

    await act(async () => {
      await result.current.installVersion(request);
    });

    expect(callCommandMock.mock.calls).toEqual([['protonup_install_version', { request }]]);
  });

  it('raises the shared installing flag while the recommended install is in flight', async () => {
    const gate = Promise.withResolvers<ProtonUpInstallResult>();
    callCommandMock.mockReturnValue(gate.promise);
    const { result } = renderHook(() => useProtonUp());

    expect(result.current.installing).toBe(false);
    let pending!: Promise<ProtonUpInstallResult>;
    act(() => {
      pending = result.current.installRecommended('GE-Proton9-1');
    });
    await waitFor(() => expect(result.current.installing).toBe(true));

    await act(async () => {
      gate.resolve(INSTALLED);
      await pending;
    });
    expect(result.current.installing).toBe(false);
    await expect(pending).resolves.toEqual(INSTALLED);
  });

  it('turns a command failure into the failed result envelope and clears installing', async () => {
    callCommandMock.mockRejectedValue(new Error('offline mode is enabled'));
    const { result } = renderHook(() => useProtonUp());

    let pending!: Promise<ProtonUpInstallResult>;
    act(() => {
      pending = result.current.installRecommended('GE-Proton9-1');
    });
    const settled = await pending;

    expect(settled).toEqual({
      success: false,
      error_kind: 'unknown',
      error_message: 'offline mode is enabled',
    });
    await waitFor(() => expect(result.current.installing).toBe(false));
  });
});
