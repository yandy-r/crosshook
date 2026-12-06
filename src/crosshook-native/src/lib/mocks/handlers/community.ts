import type {
  CommunityExportResult,
  CommunityImportPreview,
  CommunityImportResult,
  CommunityProfileIndex,
  CommunityProfileIndexEntry,
  CommunityProfileManifest,
  CommunityTapSyncResult,
} from '../../../hooks/useCommunityProfiles';
import type { CatalogImportPreview } from '../../../hooks/useImportCommunityProfile';
import { createDefaultProfile } from '../../../types/profile';
import type { CommunityTapSubscription } from '../../../types/settings';
import { getStore } from '../store';
import { resolveMockLaunchMethod } from './launchRequest';
import { appendRevision } from './profile-history';
import { emitProfilesChanged } from './profile-utils';
import { MOCK_CATALOG_PROFILE_ENTRIES } from './system';
import type { Handler } from './types';

// ---------------------------------------------------------------------------
// Synthetic data fixtures
// ---------------------------------------------------------------------------

const MOCK_TAP_URL = 'https://mock.example.invalid/community-profiles.git';
const MOCK_TAP_BRANCH = 'main';

const MOCK_TAP: CommunityTapSubscription = {
  url: MOCK_TAP_URL,
  branch: MOCK_TAP_BRANCH,
};

function makeMockManifest(gameName: string, author: string, version: string): CommunityProfileManifest {
  const profile = createDefaultProfile();
  return {
    schema_version: 1,
    metadata: {
      game_name: gameName,
      game_version: version,
      trainer_name: `${gameName} Trainer`,
      trainer_version: '1.0.0',
      proton_version: 'GE-Proton9-20',
      platform_tags: ['linux', 'steam-deck'],
      compatibility_rating: 'working',
      author,
      description: `[dev-mock] Synthetic community profile for ${gameName}`,
      trainer_sha256: null,
    },
    profile: {
      ...profile,
      game: {
        ...profile.game,
        name: gameName,
        executable_path: `/mock/games/${gameName.toLowerCase().replace(/ /g, '-')}/game.exe`,
      },
      steam: {
        ...profile.steam,
        enabled: true,
        app_id: gameName === 'Synthetic Quest' ? '9999001' : gameName === 'Dev Test Game' ? '9999002' : '9999003',
      },
      launch: {
        ...profile.launch,
        custom_env_vars: { EXAMPLE_SETTING: 'example value' },
      },
    },
  };
}

const MOCK_ENTRIES: CommunityProfileIndexEntry[] = [
  {
    tap_url: MOCK_TAP_URL,
    tap_branch: MOCK_TAP_BRANCH,
    tap_path: '/mock/taps/community-profiles',
    manifest_path: '/mock/taps/community-profiles/synthetic-quest/community.json',
    relative_path: 'synthetic-quest/community.json',
    manifest: makeMockManifest('Synthetic Quest', 'devuser', '2.1.0'),
  },
  {
    tap_url: MOCK_TAP_URL,
    tap_branch: MOCK_TAP_BRANCH,
    tap_path: '/mock/taps/community-profiles',
    manifest_path: '/mock/taps/community-profiles/dev-test-game/community.json',
    relative_path: 'dev-test-game/community.json',
    manifest: makeMockManifest('Dev Test Game', 'mockcontrib', '1.5.3'),
  },
  {
    tap_url: MOCK_TAP_URL,
    tap_branch: MOCK_TAP_BRANCH,
    tap_path: '/mock/taps/community-profiles',
    manifest_path: '/mock/taps/community-profiles/fixture-runner/community.json',
    relative_path: 'fixture-runner/community.json',
    manifest: makeMockManifest('Fixture Runner Pro', 'testdev', '0.9.1'),
  },
];

const MOCK_INDEX: CommunityProfileIndex = {
  entries: MOCK_ENTRIES,
  diagnostics: [],
};

function mockCatalogManifest(path: string): CommunityProfileManifest {
  const entry = MOCK_CATALOG_PROFILE_ENTRIES.find((entry) => entry.manifestPath === path);
  const indexed = MOCK_ENTRIES.find(
    (indexed) => indexed.manifest_path === path || (entry && indexed.manifest.metadata.game_name === entry.gameName)
  );
  if (indexed) return indexed.manifest;
  if (entry?.gameName) return makeMockManifest(entry.gameName, entry.author ?? '', entry.gameVersion ?? '');
  throw new Error('[dev-mock] community catalog manifest not found');
}

// ---------------------------------------------------------------------------
// Module-scope state
// ---------------------------------------------------------------------------

let taps: CommunityTapSubscription[] = [MOCK_TAP];

// ---------------------------------------------------------------------------
// Register function
// ---------------------------------------------------------------------------

export function registerCommunity(map: Map<string, Handler>): void {
  map.set('community_list_profiles', async (): Promise<CommunityProfileIndex> => {
    return { ...MOCK_INDEX };
  });

  map.set(
    'community_list_indexed_profiles',
    async (): Promise<Array<{ game_name: string | null; proton_version: string | null }>> => {
      return MOCK_ENTRIES.map((entry) => ({
        game_name: entry.manifest.metadata.game_name,
        proton_version: entry.manifest.metadata.proton_version,
      }));
    }
  );

  map.set('community_sync', async (): Promise<CommunityTapSyncResult[]> => {
    const result: CommunityTapSyncResult = {
      workspace: {
        subscription: { ...MOCK_TAP },
        local_path: '/mock/taps/community-profiles',
      },
      status: 'cached_fallback',
      head_commit: 'aabbccdd1122334455667788990011223344556677',
      index: { ...MOCK_INDEX },
      from_cache: true,
      last_sync_at: new Date().toISOString(),
    };
    return [result];
  });

  map.set('community_add_tap', async (args): Promise<CommunityTapSubscription[]> => {
    const { tap } = args as { tap: CommunityTapSubscription };
    if (!tap?.url?.trim()) {
      throw new Error('[dev-mock] community_add_tap: tap URL is required');
    }
    const normalized: CommunityTapSubscription = { url: tap.url.trim() };
    if (tap.branch?.trim()) {
      normalized.branch = tap.branch.trim();
    }
    if (tap.pinned_commit?.trim()) {
      normalized.pinned_commit = tap.pinned_commit.trim();
    }
    const key = `${normalized.url}::${normalized.branch ?? ''}::${normalized.pinned_commit ?? ''}`;
    const alreadyPresent = taps.some((t) => `${t.url}::${t.branch ?? ''}::${t.pinned_commit ?? ''}` === key);
    if (!alreadyPresent) {
      taps = [...taps, normalized];
    }
    return taps;
  });

  map.set('community_remove_tap', async (args): Promise<CommunityTapSubscription[]> => {
    const { tap } = args as { tap: CommunityTapSubscription };
    const key = `${tap.url}::${tap.branch ?? ''}::${tap.pinned_commit ?? ''}`;
    taps = taps.filter((t) => `${t.url}::${t.branch ?? ''}::${t.pinned_commit ?? ''}` !== key);
    return taps;
  });

  map.set('community_prepare_import', async (args): Promise<CommunityImportPreview> => {
    const { path } = args as { path: string };
    const entry = MOCK_ENTRIES[0];
    if (!entry) {
      throw new Error('[dev-mock] community_prepare_import: no mock entry available');
    }
    return {
      profile_name: 'synthetic-quest',
      source_path: path ?? entry.manifest_path,
      profile: {
        ...entry.manifest.profile,
        launch: { ...entry.manifest.profile.launch, method: resolveMockLaunchMethod(entry.manifest.profile) },
      },
      manifest: entry.manifest,
      required_prefix_deps: [],
    };
  });

  map.set('community_export_profile', async (args): Promise<CommunityExportResult> => {
    const { profileName, outputPath } = args as { profileName: string; outputPath: string };
    const trimmed = (profileName ?? '').trim();
    if (!trimmed) {
      throw new Error('[dev-mock] community_export_profile: profileName is required');
    }
    const entry = MOCK_ENTRIES.find((e) => e.manifest.metadata.game_name.toLowerCase() === trimmed.toLowerCase());
    if (!entry) {
      throw new Error(`[dev-mock] community_export_profile: profile not found: ${profileName}`);
    }
    return {
      profile_name: trimmed,
      output_path: outputPath ?? `/mock/export/${trimmed.replace(/\s+/g, '-')}.json`,
      manifest: entry.manifest,
    };
  });

  map.set('community_prepare_catalog_import', async (args): Promise<CatalogImportPreview> => {
    const { path } = args as { path: string };
    const manifest = mockCatalogManifest(path);
    return { profile: structuredClone(manifest.profile), revision: JSON.stringify(manifest) };
  });

  map.set('community_import_profile', async (args): Promise<CommunityImportResult> => {
    const { path } = args as { path: string };
    return importMockCatalogManifest(path, mockCatalogManifest(path));
  });

  map.set('community_import_catalog_revision', async (args): Promise<CommunityImportResult> => {
    const { path, expectedRevision } = args as { path: string; expectedRevision: string };
    const manifest = mockCatalogManifest(path);
    if (expectedRevision !== JSON.stringify(manifest)) {
      throw new Error('The community profile changed. Open it again to review the new version.');
    }
    return importMockCatalogManifest(path, manifest);
  });
}

function importMockCatalogManifest(path: string, manifest: CommunityProfileManifest): CommunityImportResult {
  // The backend writer records one import revision and emits one event with the
  // name actually used, including a suffix when the base name is taken.
  const profileName = uniqueImportName(manifest.metadata.game_name.toLowerCase().replace(/\s+/g, '-'));
  getStore().profiles.set(profileName, structuredClone(manifest.profile));
  appendRevision(profileName, 'import');
  emitProfilesChanged({ reason: { kind: 'imported' }, names: [profileName] });
  return {
    profile_name: profileName,
    source_path: path,
    profile_path: `/home/devuser/.config/crosshook/profiles/${profileName}.toml`,
    profile: manifest.profile,
    manifest,
  };
}

/** Highest `-N` suffix the backend tries before failing with `AlreadyExists`. */
const MAX_UNIQUE_NAME_SUFFIX = 1000;

function uniqueImportName(base: string): string {
  const { profiles } = getStore();
  if (!profiles.has(base)) {
    return base;
  }
  for (let suffix = 2; suffix <= MAX_UNIQUE_NAME_SUFFIX; suffix += 1) {
    const candidate = `${base}-${suffix}`;
    if (!profiles.has(candidate)) {
      return candidate;
    }
  }
  throw new Error(`[dev-mock] a profile named '${base}' already exists`);
}

export function resetCommunityMockState(): void {
  taps = [{ ...MOCK_TAP }];
}
