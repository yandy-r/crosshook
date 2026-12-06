import { renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { getStore } from '@/lib/mocks/store';
import { configureMockHandlers, mockCallCommand } from '@/test/render';
import { useImportCommunityProfile } from '../useImportCommunityProfile';

const path = '/mock/taps/community-profiles/synthetic-quest/community.json';

vi.mock('@/lib/ipc', () => ({ callCommand: mockCallCommand }));

describe('useImportCommunityProfile', () => {
  beforeEach(() => {
    configureMockHandlers();
  });

  it('uses the read-only catalog preview command before the caller decides to import', async () => {
    const { result } = renderHook(() => useImportCommunityProfile());

    const preview = await result.current.prepareCatalogImport(path);
    expect(preview.profile.launch.custom_env_vars).toEqual({ EXAMPLE_SETTING: 'example value' });
    expect(getStore().profiles.size).toBe(0);
    await expect(result.current.importCommunityProfile(path, 'stale-revision')).rejects.toThrow('profile changed');
    expect(getStore().profiles.size).toBe(0);
  });

  it('resolves with the backend CommunityImportResult, including the name actually written', async () => {
    const { result } = renderHook(() => useImportCommunityProfile());

    const preview = await result.current.prepareCatalogImport(path);
    await result.current.importCommunityProfile(path, preview.revision);
    const imported = await result.current.importCommunityProfile(path, preview.revision);

    expect(imported.profile_name).toBe('synthetic-quest-2');
    expect(imported.profile_path).toBe('/home/devuser/.config/crosshook/profiles/synthetic-quest-2.toml');
    expect(getStore().profiles.get(imported.profile_name)).toEqual(preview.profile);
  });
});
