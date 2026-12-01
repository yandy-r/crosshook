import { createDefaultProfile, type GameProfile } from '../../../types/profile';
import type { SteamLibraryGame, SteamLibraryImportResult, SteamLibraryScanResult } from '../../../types/steam-library';
import { getStore } from '../store';
import { appendRevision } from './profile-history';
import { emitProfilesChanged, uniqueProfileName } from './profile-utils';
import type { Handler } from './types';

const MOCK_STEAM_ROOT = '/mock/steam';
const MOCK_MISSING_ROOT = '/mock/steam-missing';
const APP_ID_RE = /^\d{1,12}$/;

type MockGame = Omit<SteamLibraryGame, 'existing_profile'>;

function makeMockGame(
  appId: string,
  name: string,
  dir: string,
  overrides: Partial<Pick<MockGame, 'proton_path' | 'executable_path'>> = {}
): MockGame {
  return {
    app_id: appId,
    name,
    install_dir: `${MOCK_STEAM_ROOT}/steamapps/common/${dir}`,
    library_path: MOCK_STEAM_ROOT,
    compatdata_path: `${MOCK_STEAM_ROOT}/steamapps/compatdata/${appId}`,
    proton_path: `${MOCK_STEAM_ROOT}/steamapps/common/Proton 9.0/proton`,
    executable_path: `${MOCK_STEAM_ROOT}/steamapps/common/${dir}/${dir}.exe`,
    ...overrides,
  };
}

const MAX_IMPORT_APP_IDS = 2000;
const MAX_SUGGESTED_NAME_CHARS = 64;

/** Scan order, as the backend: case-insensitive name, then numeric app id. */
const MOCK_GAMES: readonly MockGame[] = [
  makeMockGame('9999010', 'Synthetic Odyssey', 'SyntheticOdyssey'),
  makeMockGame('9999020', 'Dev Arena', 'DevArena', { executable_path: null }),
  makeMockGame('9999030', 'Mock Racer', 'MockRacer', { proton_path: null }),
].sort((a, b) => {
  const byName = a.name.toLowerCase().localeCompare(b.name.toLowerCase());
  return byName !== 0 ? byName : Number(a.app_id) - Number(b.app_id);
});

/**
 * Map of Steam App ID to owning profile name. A profile owns its trimmed
 * `steam.app_id`, else its trimmed `runtime.steam_app_id`; when several profiles
 * share an ID the lexicographically smallest name wins.
 */
function profilesBySteamAppId(): Map<string, string> {
  const owners = new Map<string, string>();
  for (const [name, profile] of getStore().profiles) {
    const appId = profile.steam.app_id.trim() || profile.runtime?.steam_app_id?.trim();
    if (!appId) continue;
    const current = owners.get(appId);
    if (current === undefined || name < current) owners.set(appId, name);
  }
  return owners;
}

/** Slugified game name capped at 64 characters, or `steam-<id>` when nothing alphanumeric remains. */
export function slugifyGameName(name: string, appId: string): string {
  const slug = name
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, '-')
    .replace(/^-+|-+$/g, '');
  const capped = Array.from(slug).slice(0, MAX_SUGGESTED_NAME_CHARS).join('').replace(/-+$/, '');
  return capped === '' ? `steam-${appId}` : capped;
}

function buildProfile(game: MockGame): GameProfile {
  const profile = createDefaultProfile();
  profile.game.name = game.name;
  profile.game.executable_path = game.executable_path ?? '';
  profile.steam.enabled = true;
  profile.steam.app_id = game.app_id;
  profile.steam.compatdata_path = game.compatdata_path;
  profile.steam.proton_path = game.proton_path ?? '';
  profile.launch.method = 'steam_applaunch';
  return profile;
}

export function registerSteamLibrary(map: Map<string, Handler>): void {
  map.set('steam_library_scan', async (args): Promise<SteamLibraryScanResult> => {
    const path =
      (args as { steamClientInstallPath?: string | null } | undefined)?.steamClientInstallPath?.trim() || null;

    if (path === MOCK_MISSING_ROOT) {
      return {
        games: [],
        skipped: [],
        diagnostics: [`Unable to read ${MOCK_MISSING_ROOT}/steamapps/libraryfolders.vdf`],
      };
    }

    const owners = profilesBySteamAppId();
    return {
      games: MOCK_GAMES.map((game) => ({ ...game, existing_profile: owners.get(game.app_id) ?? null })),
      skipped: [
        { app_id: '9999040', name: 'Synthetic Redistributables', reason: 'tool' },
        { app_id: '9999050', name: 'Native Penguin', reason: 'native_linux' },
      ],
      diagnostics: [],
    };
  });

  map.set('steam_library_import', async (args): Promise<SteamLibraryImportResult> => {
    const { appIds, steamClientInstallPath } = args as { appIds: string[]; steamClientInstallPath?: string | null };
    if (!Array.isArray(appIds)) {
      throw new Error('[dev-mock] steam_library_import: appIds is required');
    }
    if (appIds.length > MAX_IMPORT_APP_IDS) {
      throw new Error('[dev-mock] steam_library_import: too many App IDs');
    }
    const requested: string[] = [];
    for (const raw of appIds) {
      const appId = typeof raw === 'string' ? raw.trim() : '';
      if (!APP_ID_RE.test(appId)) {
        throw new Error(`[dev-mock] steam_library_import: invalid app id "${String(raw)}"`);
      }
      if (!requested.includes(appId)) requested.push(appId);
    }

    const result: SteamLibraryImportResult = { imported: [], skipped: [], failed: [] };
    if (requested.length === 0) return result;

    const available = steamClientInstallPath?.trim() === MOCK_MISSING_ROOT ? [] : MOCK_GAMES;
    const games: MockGame[] = [];
    for (const appId of requested) {
      const game = available.find((candidate) => candidate.app_id === appId);
      if (game) games.push(game);
      else result.skipped.push({ app_id: appId, reason: 'not_found' });
    }

    const store = getStore();
    const owners = profilesBySteamAppId();
    for (const game of games) {
      if (owners.has(game.app_id)) {
        result.skipped.push({ app_id: game.app_id, reason: 'already_imported' });
        continue;
      }

      const profileName = uniqueProfileName(slugifyGameName(game.name, game.app_id), new Set(store.profiles.keys()));
      store.profiles.set(profileName, buildProfile(game));
      appendRevision(profileName, 'import');
      result.imported.push({ app_id: game.app_id, profile_name: profileName });
    }

    if (result.imported.length > 0) {
      emitProfilesChanged({ reason: { kind: 'imported' }, names: result.imported.map((entry) => entry.profile_name) });
    }
    return result;
  });
}
