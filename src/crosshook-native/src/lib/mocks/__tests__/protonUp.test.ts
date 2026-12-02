import { beforeEach, describe, expect, it } from 'vitest';
import { configureMockHandlers, mockCallCommand } from '@/test/render';
import type { ProtonUpInstallResult, ProtonUpSuggestion } from '../../../types/protonup';

describe('mock protonup suggestion and recommended install', () => {
  beforeEach(() => {
    configureMockHandlers();
  });

  it('suggests for a known game through the shared suggestion logic', async () => {
    // GE-Proton9-20 is the synthetic community recommendation and is not in
    // the synthetic GE catalog, so the runtime is reported as missing.
    const suggestion = await mockCallCommand<ProtonUpSuggestion>('protonup_suggest_for_game', {
      gameName: '  Synthetic QUEST ',
      steamClientInstallPath: '/mock/steam',
    });

    expect(suggestion.status).toBe('missing');
    expect(suggestion.community_version).toBe('GE-Proton9-20');
    expect(suggestion.recommended_version).toBeTruthy();
  });

  it('returns unknown with no fields for an unknown or blank game', async () => {
    await expect(
      mockCallCommand<ProtonUpSuggestion>('protonup_suggest_for_game', { gameName: 'Unknown Game' })
    ).resolves.toEqual({ status: 'unknown' });
    await expect(
      mockCallCommand<ProtonUpSuggestion>('protonup_suggest_for_game', { gameName: '   ' })
    ).resolves.toEqual({ status: 'unknown' });
  });

  it('installs through the first catalog listing the version and the default root', async () => {
    // GE-Proton9-27 is a GE-Proton catalog version.
    const ge = await mockCallCommand<ProtonUpInstallResult>('protonup_install_recommended', {
      version: ' GE-Proton9-26 ',
    });
    expect(ge).toEqual({
      success: true,
      installed_path: '/home/devuser/.steam/root/compatibilitytools.d/GE-Proton9-26',
    });

    // proton-cachyos-9.0-1 is only in the Proton-CachyOS catalog.
    const cachyos = await mockCallCommand<ProtonUpInstallResult>('protonup_install_recommended', {
      version: 'proton-cachyos-9.0-1',
    });
    expect(cachyos.success).toBe(true);
    expect(cachyos.installed_path).toBe('/home/devuser/.steam/root/compatibilitytools.d/proton-cachyos-9.0-1');
  });

  it('fails without installing when no catalog lists the version', async () => {
    const result = await mockCallCommand<ProtonUpInstallResult>('protonup_install_recommended', {
      version: 'GE-Proton99-0',
    });

    expect(result.success).toBe(false);
    expect(result.installed_path).toBeUndefined();
  });
});
