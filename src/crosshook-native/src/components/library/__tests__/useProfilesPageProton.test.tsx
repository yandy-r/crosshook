import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ProtonInstallOption } from '@/types/proton';
import type { InstallRootDescriptor, ProtonUpInstallResult, ProtonUpSuggestion } from '@/types/protonup';
import { useProfilesPageProton } from '../profiles/useProfilesPageProton';

const callCommandMock = vi.fn();
const installVersionMock = vi.fn();
const installRecommendedMock = vi.fn();

vi.mock('@/lib/ipc', () => ({
  callCommand: (name: string, args?: unknown) => callCommandMock(name, args),
}));

vi.mock('@/hooks/useProtonUp', () => ({
  useProtonUp: () => ({
    versions: [],
    cacheMeta: null,
    catalogLoading: false,
    catalogError: null,
    refreshCatalog: vi.fn(),
    installVersion: installVersionMock,
    installRecommended: installRecommendedMock,
    installing: false,
  }),
}));

const unsortedInstalls: ProtonInstallOption[] = [
  { name: 'GE-Proton9-2', path: '/compat/ge-2', is_official: false },
  { name: 'Proton Experimental', path: '/compat/experimental', is_official: true },
  { name: 'GE-Proton9-1', path: '/compat/ge-1', is_official: false },
];

const suggestion: ProtonUpSuggestion = {
  status: 'missing',
  community_version: 'GE-Proton9-1',
  recommended_version: 'GE-Proton9-1',
};

const writableRoots: InstallRootDescriptor[] = [
  { kind: 'native-steam', path: '/compat/root', writable: true, reason: null },
];

function commandNames(): string[] {
  return callCommandMock.mock.calls.map(([name]: [string]) => name);
}

function callsTo(name: string): unknown[][] {
  return callCommandMock.mock.calls.filter(([called]) => called === name).map(([, args]) => [args]);
}

function renderHookWith(overrides: Partial<Parameters<typeof useProfilesPageProton>[0]> = {}) {
  return renderHook(() =>
    useProfilesPageProton({
      effectiveSteamClientInstallPath: '/home/yandy/.steam',
      gameName: 'Synthetic Quest',
      selectedProfile: 'Synthetic Quest',
      ...overrides,
    })
  );
}

describe('useProfilesPageProton', () => {
  beforeEach(() => {
    callCommandMock.mockReset();
    installVersionMock.mockReset();
    installRecommendedMock.mockReset();
    callCommandMock.mockImplementation((name: string) => {
      if (name === 'list_proton_installs') {
        return Promise.resolve(unsortedInstalls);
      }
      if (name === 'protonup_suggest_for_game') {
        return Promise.resolve(suggestion);
      }
      if (name === 'protonup_resolve_install_roots') {
        return Promise.resolve(writableRoots);
      }
      throw new Error(`[test-mock] unhandled command ${name}`);
    });
  });

  it('loads sorted Proton installs and the suggestion through one backend command', async () => {
    const { result } = renderHookWith();

    await waitFor(() => {
      expect(result.current.protonInstalls.map((install) => install.name)).toEqual([
        'Proton Experimental',
        'GE-Proton9-1',
        'GE-Proton9-2',
      ]);
    });

    await waitFor(() => {
      expect(result.current.suggestion).toEqual(suggestion);
    });
    expect(callsTo('protonup_suggest_for_game')).toEqual([
      [{ gameName: 'Synthetic Quest', steamClientInstallPath: '/home/yandy/.steam' }],
    ]);
    expect(callsTo('list_proton_installs')[0]).toEqual([{ steamClientInstallPath: '/home/yandy/.steam' }]);
  });

  it('no longer scans community rows or provider catalogs from the frontend', async () => {
    const { result } = renderHookWith();

    await waitFor(() => {
      expect(result.current.suggestion).toEqual(suggestion);
    });

    const names = commandNames();
    expect(names).not.toContain('community_list_indexed_profiles');
    expect(names).not.toContain('protonup_list_available_versions');
    expect(names).not.toContain('protonup_get_suggestion');
    expect(names).not.toContain('protonup_install_version');
    expect(installVersionMock).not.toHaveBeenCalled();
  });

  it('omits the Steam path when it is blank', async () => {
    const { result } = renderHookWith({ effectiveSteamClientInstallPath: '   ' });

    await waitFor(() => {
      expect(result.current.suggestion).toEqual(suggestion);
    });
    expect(callsTo('protonup_suggest_for_game')).toEqual([[{ gameName: 'Synthetic Quest' }]]);
  });

  it.each([
    ['a blank game name', { gameName: '   ' }],
    ['no selected profile', { selectedProfile: '' }],
  ])('asks for no suggestion with %s', async (_label, overrides) => {
    const { result } = renderHookWith(overrides);

    await waitFor(() => {
      expect(result.current.protonInstalls).toHaveLength(3);
    });
    expect(callsTo('protonup_suggest_for_game')).toEqual([]);
    expect(result.current.suggestion).toBeNull();
  });

  it('treats an unknown recommendation as no banner-worthy suggestion', async () => {
    callCommandMock.mockImplementation((name: string) => {
      if (name === 'list_proton_installs') {
        return Promise.resolve(unsortedInstalls);
      }
      if (name === 'protonup_suggest_for_game') {
        return Promise.resolve({ status: 'unknown' } satisfies ProtonUpSuggestion);
      }
      throw new Error(`[test-mock] unhandled command ${name}`);
    });

    const { result } = renderHookWith();

    await waitFor(() => {
      expect(result.current.suggestion).toEqual({ status: 'unknown' });
    });
    await act(async () => {
      await result.current.handleInstallSuggestedVersion();
    });
    expect(installRecommendedMock).not.toHaveBeenCalled();
  });

  it('silently keeps the suggestion empty when the command fails', async () => {
    callCommandMock.mockImplementation((name: string) => {
      if (name === 'list_proton_installs') {
        return Promise.resolve(unsortedInstalls);
      }
      return Promise.reject(new Error('metadata store unavailable'));
    });

    const { result } = renderHookWith();

    await waitFor(() => {
      expect(result.current.protonInstalls).toHaveLength(3);
    });
    expect(callsTo('protonup_suggest_for_game')).toHaveLength(1);
    expect(result.current.suggestion).toBeNull();
    expect(result.current.protonInstallsError).toBeNull();
  });

  it('installs the recommended version through the backend, reloads and dismisses', async () => {
    installRecommendedMock.mockResolvedValue({
      success: true,
      installed_path: '/compat/GE-Proton9-1',
    } satisfies ProtonUpInstallResult);
    const { result } = renderHookWith();

    await waitFor(() => {
      expect(result.current.suggestion).toEqual(suggestion);
    });
    expect(result.current.suggestionDismissed).toBe(false);
    const loadsBefore = callsTo('list_proton_installs').length;

    await act(async () => {
      await result.current.handleInstallSuggestedVersion();
    });

    expect(installRecommendedMock).toHaveBeenCalledTimes(1);
    expect(installRecommendedMock).toHaveBeenCalledWith('GE-Proton9-1');
    expect(callsTo('list_proton_installs')).toHaveLength(loadsBefore + 1);
    expect(result.current.suggestionInstallError).toBeNull();
    expect(result.current.suggestionDismissed).toBe(true);
  });

  it.each([
    [
      'the error message when present',
      { success: false, error_message: 'offline mode is enabled' },
      'offline mode is enabled',
    ],
    ['the error kind without a message', { success: false, error_kind: 'network_error' }, 'network_error'],
    ['a fixed text without either', { success: false }, 'Install failed'],
  ])('surfaces %s and keeps the suggestion', async (_label, installResult, expectedError) => {
    installRecommendedMock.mockResolvedValue(installResult satisfies ProtonUpInstallResult);
    const { result } = renderHookWith();

    await waitFor(() => {
      expect(result.current.suggestion).toEqual(suggestion);
    });
    const loadsBefore = callsTo('list_proton_installs').length;
    await act(async () => {
      await result.current.handleInstallSuggestedVersion();
    });

    expect(result.current.suggestionInstallError).toBe(expectedError);
    expect(result.current.suggestionDismissed).toBe(false);
    expect(callsTo('list_proton_installs')).toHaveLength(loadsBefore);
  });

  it('dismisses the suggestion on demand without installing', async () => {
    const { result } = renderHookWith();

    await waitFor(() => {
      expect(result.current.suggestion).toEqual(suggestion);
    });
    act(() => {
      result.current.setSuggestionDismissed(true);
    });

    expect(result.current.suggestionDismissed).toBe(true);
    expect(installRecommendedMock).not.toHaveBeenCalled();
  });

  describe('suggestion install gate', () => {
    it('enables the install when the backend reports a writable trusted root, even without a Steam path', async () => {
      const { result } = renderHookWith({ effectiveSteamClientInstallPath: '' });

      await waitFor(() => {
        expect(result.current.hasWritableInstallRoot).toBe(true);
      });
      expect(callsTo('protonup_resolve_install_roots')).toEqual([[undefined]]);
    });

    it('lists no install roots without an installable suggestion', async () => {
      callCommandMock.mockImplementation((name: string) => {
        if (name === 'list_proton_installs') {
          return Promise.resolve(unsortedInstalls);
        }
        if (name === 'protonup_suggest_for_game') {
          return Promise.resolve({ status: 'unknown' } satisfies ProtonUpSuggestion);
        }
        throw new Error(`[test-mock] unhandled command ${name}`);
      });

      const { result } = renderHookWith();

      await waitFor(() => {
        expect(result.current.suggestion).toEqual({ status: 'unknown' });
      });
      expect(callsTo('protonup_resolve_install_roots')).toEqual([]);
      expect(result.current.hasWritableInstallRoot).toBe(false);
    });

    it.each([
      ['no root is writable', () => Promise.resolve([{ ...writableRoots[0], writable: false }])],
      ['the root listing fails', () => Promise.reject(new Error('task failed'))],
    ])('keeps the install disabled when %s', async (_label, roots) => {
      callCommandMock.mockImplementation((name: string) => {
        if (name === 'list_proton_installs') {
          return Promise.resolve(unsortedInstalls);
        }
        if (name === 'protonup_suggest_for_game') {
          return Promise.resolve(suggestion);
        }
        if (name === 'protonup_resolve_install_roots') {
          return roots();
        }
        throw new Error(`[test-mock] unhandled command ${name}`);
      });

      const { result } = renderHookWith();

      await waitFor(() => {
        expect(callsTo('protonup_resolve_install_roots')).toHaveLength(1);
      });
      await waitFor(() => {
        expect(result.current.suggestion).toEqual(suggestion);
      });
      expect(result.current.hasWritableInstallRoot).toBe(false);
    });
  });
});
