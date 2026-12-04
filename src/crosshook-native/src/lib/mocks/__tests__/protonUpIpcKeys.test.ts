import { beforeEach, describe, expect, it } from 'vitest';
import { configureMockHandlers, mockCallCommand } from '@/test/render';
import type { InstallRootDescriptor, ProtonUpCatalogResponse, ProtonUpSuggestion } from '../../../types/protonup';

// Tauri 2 reads camelCase top-level invoke keys only and silently drops
// snake_case ones. The protonup mocks reject snake_case keys so that drift
// fails in browser dev mode instead of hiding behind a tolerant mock.
describe('mock protonup handlers read camelCase invoke keys only', () => {
  beforeEach(() => {
    configureMockHandlers();
  });

  it.each([
    ['protonup_list_available_versions', { provider: 'ge-proton', force_refresh: true }, 'force_refresh'],
    [
      'protonup_suggest_for_game',
      { gameName: 'Synthetic Quest', steam_client_install_path: '/mock/steam' },
      'steam_client_install_path',
    ],
    [
      'protonup_get_suggestion',
      { communityVersion: 'GE-Proton9-20', steam_client_install_path: '/mock/steam' },
      'steam_client_install_path',
    ],
    ['protonup_cancel_install', { op_id: 'mock-op-1' }, 'op_id'],
    ['protonup_uninstall_version', { tool_path: '/mock/tool' }, 'tool_path'],
  ])('%s rejects the snake_case key', async (command, args, key) => {
    await expect(mockCallCommand(command, args)).rejects.toThrow(key);
  });

  it.each([
    ['protonup_cancel_install', { opId: 'mock-op-unknown' }, false],
    ['protonup_plan_uninstall_version', { toolPath: '/mock/tool' }, expect.objectContaining({ success: true })],
    ['protonup_uninstall_version', { toolPath: '/mock/tool' }, expect.objectContaining({ success: true })],
  ])('%s accepts the camelCase keys', async (command, args, expected) => {
    await expect(mockCallCommand(command, args)).resolves.toEqual(expected);
  });

  it('forces a live catalog fetch only when forceRefresh is true', async () => {
    const first = await mockCallCommand<ProtonUpCatalogResponse>('protonup_list_available_versions', {
      provider: 'ge-proton',
      forceRefresh: false,
    });
    const cached = await mockCallCommand<ProtonUpCatalogResponse>('protonup_list_available_versions', {
      provider: 'ge-proton',
      forceRefresh: false,
    });
    expect(cached.cache.fetched_at).toBe(first.cache.fetched_at);

    const refreshed = await mockCallCommand<ProtonUpCatalogResponse>('protonup_list_available_versions', {
      provider: 'ge-proton',
      forceRefresh: true,
    });
    expect(refreshed.cache.fetched_at).not.toBe(first.cache.fetched_at);
    expect(refreshed.versions.length).toBeGreaterThan(0);
  });

  it('suggests with the camelCase Steam path', async () => {
    const suggestion = await mockCallCommand<ProtonUpSuggestion>('protonup_suggest_for_game', {
      gameName: 'Synthetic Quest',
      steamClientInstallPath: '/mock/steam',
    });
    expect(suggestion.status).toBe('missing');
  });

  it('lists install roots without arguments', async () => {
    const roots = await mockCallCommand<InstallRootDescriptor[]>('protonup_resolve_install_roots');
    expect(roots.some((root) => root.writable)).toBe(true);
  });

  it.each([
    ['steamClientInstallPath', { steamClientInstallPath: '/mock/steam' }],
    ['steam_client_install_path', { steam_client_install_path: '/mock/steam' }],
  ])('rejects a Steam path for install-root listing (%s)', async (key, args) => {
    await expect(mockCallCommand('protonup_resolve_install_roots', args)).rejects.toThrow(key);
  });
});
