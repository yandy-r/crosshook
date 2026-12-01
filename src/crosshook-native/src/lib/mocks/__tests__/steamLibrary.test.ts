import { beforeEach, describe, expect, it } from 'vitest';
import { configureMockHandlers, mockCallCommand } from '@/test/render';
import { createDefaultProfile } from '../../../types/profile';
import type { SteamLibraryImportResult, SteamLibraryScanResult } from '../../../types/steam-library';
import { subscribeEvent } from '../../events';
import { slugifyGameName } from '../handlers/steam-library';

async function captureProfilesChanged(): Promise<unknown[]> {
  const payloads: unknown[] = [];
  await subscribeEvent<unknown>('profiles-changed', (event) => {
    payloads.push(event.payload);
  });
  return payloads;
}

async function saveProfile(name: string, appId: string, runtimeAppId?: string): Promise<void> {
  const data = createDefaultProfile();
  data.steam.app_id = appId;
  if (runtimeAppId !== undefined) data.runtime.steam_app_id = runtimeAppId;
  await mockCallCommand('profile_save', { name, data });
}

describe('mock steam library commands', () => {
  let payloads: unknown[];

  beforeEach(async () => {
    configureMockHandlers();
    await mockCallCommand('profile_list');
    payloads = await captureProfilesChanged();
  });

  it('scan returns games sorted by name then id, and skipped apps, with no existing profiles initially', async () => {
    const scan = await mockCallCommand<SteamLibraryScanResult>('steam_library_scan', {
      steamClientInstallPath: null,
    });
    expect(scan.games.map((game) => game.name)).toEqual(['Dev Arena', 'Mock Racer', 'Synthetic Odyssey']);
    expect(scan.games.map((game) => game.app_id)).toEqual(['9999020', '9999030', '9999010']);
    expect(scan.games.every((game) => game.existing_profile === null)).toBe(true);
    expect(scan.skipped.map((app) => app.app_id)).toEqual(['9999040', '9999050']);
    expect(scan.skipped.map((app) => app.reason)).toEqual(['tool', 'native_linux']);
    expect(scan.diagnostics).toEqual([]);
  });

  it('scan reports a missing library and treats a blank or omitted path as the default scan', async () => {
    const missing = await mockCallCommand<SteamLibraryScanResult>('steam_library_scan', {
      steamClientInstallPath: '/mock/steam-missing',
    });
    expect(missing.games).toEqual([]);
    expect(missing.diagnostics).toEqual(['Unable to read /mock/steam-missing/steamapps/libraryfolders.vdf']);

    const blank = await mockCallCommand<SteamLibraryScanResult>('steam_library_scan', { steamClientInstallPath: '  ' });
    expect(blank.games).toHaveLength(3);
    const omitted = await mockCallCommand<SteamLibraryScanResult>('steam_library_scan', {});
    expect(omitted.games).toHaveLength(3);
  });

  it('import writes profiles, emits one imported event and marks existing_profile on rescan', async () => {
    const result = await mockCallCommand<SteamLibraryImportResult>('steam_library_import', {
      appIds: ['9999010', '9999020', '9999010', '999'],
      steamClientInstallPath: null,
    });
    expect(result.imported).toEqual([
      { app_id: '9999010', profile_name: 'synthetic-odyssey' },
      { app_id: '9999020', profile_name: 'dev-arena' },
    ]);
    expect(result.skipped).toEqual([{ app_id: '999', reason: 'not_found' }]);
    expect(result.failed).toEqual([]);
    expect(payloads).toEqual([{ reason: { kind: 'imported' }, names: ['synthetic-odyssey', 'dev-arena'] }]);

    const profile = await mockCallCommand<{ steam: { app_id: string; enabled: boolean }; launch: { method: string } }>(
      'profile_load',
      { name: 'synthetic-odyssey' }
    );
    expect(profile.steam.app_id).toBe('9999010');
    expect(profile.steam.enabled).toBe(true);
    expect(profile.launch.method).toBe('steam_applaunch');

    const scan = await mockCallCommand<SteamLibraryScanResult>('steam_library_scan', {
      steamClientInstallPath: null,
    });
    expect(scan.games.map((game) => game.existing_profile)).toEqual(['dev-arena', null, 'synthetic-odyssey']);
  });

  it('importing the same id again is skipped as already_imported and emits nothing', async () => {
    await mockCallCommand('steam_library_import', { appIds: ['9999030'], steamClientInstallPath: null });
    payloads.length = 0;

    const second = await mockCallCommand<SteamLibraryImportResult>('steam_library_import', {
      appIds: ['9999030'],
      steamClientInstallPath: null,
    });
    expect(second.imported).toEqual([]);
    expect(second.skipped).toEqual([{ app_id: '9999030', reason: 'already_imported' }]);
    expect(payloads).toEqual([]);
  });

  it('trims ids before validating and de-duplicating', async () => {
    const result = await mockCallCommand<SteamLibraryImportResult>('steam_library_import', {
      appIds: [' 9999010 ', '9999010', '\t9999010'],
      steamClientInstallPath: null,
    });
    expect(result.imported).toEqual([{ app_id: '9999010', profile_name: 'synthetic-odyssey' }]);
    expect(result.skipped).toEqual([]);
  });

  it('rejects more than 2000 ids before importing anything', async () => {
    const appIds = Array.from({ length: 2001 }, () => '9999010');
    await expect(mockCallCommand('steam_library_import', { appIds, steamClientInstallPath: null })).rejects.toThrow(
      '[dev-mock] steam_library_import: too many App IDs'
    );
    expect(payloads).toEqual([]);
  });

  it('returns an empty result and emits nothing for an empty request', async () => {
    const result = await mockCallCommand<SteamLibraryImportResult>('steam_library_import', {
      appIds: [],
      steamClientInstallPath: null,
    });
    expect(result).toEqual({ imported: [], skipped: [], failed: [] });
    expect(payloads).toEqual([]);
  });

  it('lists not_found skips first in request order, then already_imported in request order', async () => {
    await mockCallCommand('steam_library_import', { appIds: ['9999010', '9999030'], steamClientInstallPath: null });
    payloads.length = 0;

    const result = await mockCallCommand<SteamLibraryImportResult>('steam_library_import', {
      appIds: ['9999030', '777', '9999010', '555'],
      steamClientInstallPath: null,
    });
    expect(result.imported).toEqual([]);
    expect(result.skipped).toEqual([
      { app_id: '777', reason: 'not_found' },
      { app_id: '555', reason: 'not_found' },
      { app_id: '9999030', reason: 'already_imported' },
      { app_id: '9999010', reason: 'already_imported' },
    ]);
    expect(payloads).toEqual([]);
  });

  it('reports every id as not_found when the library is missing', async () => {
    const result = await mockCallCommand<SteamLibraryImportResult>('steam_library_import', {
      appIds: ['9999010', '9999020'],
      steamClientInstallPath: '/mock/steam-missing',
    });
    expect(result.imported).toEqual([]);
    expect(result.skipped).toEqual([
      { app_id: '9999010', reason: 'not_found' },
      { app_id: '9999020', reason: 'not_found' },
    ]);
    expect(payloads).toEqual([]);
  });

  it('suffixes the profile name when the slug is already taken', async () => {
    await saveProfile('synthetic-odyssey', '');
    payloads.length = 0;

    const result = await mockCallCommand<SteamLibraryImportResult>('steam_library_import', {
      appIds: ['9999010'],
      steamClientInstallPath: null,
    });
    expect(result.imported).toEqual([{ app_id: '9999010', profile_name: 'synthetic-odyssey-2' }]);
    expect(payloads).toEqual([{ reason: { kind: 'imported' }, names: ['synthetic-odyssey-2'] }]);
  });

  it('sets existing_profile for an owned id, via steam or runtime app id, picking the smallest name', async () => {
    await saveProfile('zeta', '9999010');
    await saveProfile('alpha', '', ' 9999010 ');
    await saveProfile('mid', '', '9999020');

    const scan = await mockCallCommand<SteamLibraryScanResult>('steam_library_scan', {
      steamClientInstallPath: null,
    });
    const byId = Object.fromEntries(scan.games.map((game) => [game.app_id, game.existing_profile]));
    expect(byId).toEqual({ '9999010': 'alpha', '9999020': 'mid', '9999030': null });

    const result = await mockCallCommand<SteamLibraryImportResult>('steam_library_import', {
      appIds: ['9999010'],
      steamClientInstallPath: null,
    });
    expect(result.skipped).toEqual([{ app_id: '9999010', reason: 'already_imported' }]);
  });

  it('rejects a missing appIds array and invalid ids without emitting', async () => {
    await expect(mockCallCommand('steam_library_import', { steamClientInstallPath: null })).rejects.toThrow(
      '[dev-mock] steam_library_import: appIds is required'
    );
    await expect(
      mockCallCommand('steam_library_import', { appIds: ['9999010', '../x'], steamClientInstallPath: null })
    ).rejects.toThrow('[dev-mock] steam_library_import: invalid app id "../x"');
    expect(payloads).toEqual([]);
  });
});

describe('slugifyGameName', () => {
  it('collapses separators and lowercases', () => {
    expect(slugifyGameName('  Dev: Arena!! ', '1')).toBe('dev-arena');
  });

  it('falls back to steam-<id> when no alphanumerics remain', () => {
    expect(slugifyGameName('!!! ---', '9999010')).toBe('steam-9999010');
  });

  it('caps at 64 characters and trims a trailing dash', () => {
    const name = `${'a'.repeat(63)} bbb`;
    expect(slugifyGameName(name, '1')).toBe('a'.repeat(63));
    expect(slugifyGameName('a'.repeat(100), '1')).toBe('a'.repeat(64));
  });
});
