import { fireEvent, render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DEFAULT_APP_SETTINGS } from '@/types/settings';
import { SettingsPage } from '../SettingsPage';

const usePreferencesContextMock = vi.fn();

vi.mock('@/context/PreferencesContext', () => ({
  usePreferencesContext: () => usePreferencesContextMock(),
}));

vi.mock('@/context/ProfileContext', () => ({
  useProfileContext: () => ({ steamClientInstallPath: '' }),
}));

// Keep the page test on the save wiring, not on every section's IPC.
vi.mock('@/components/SettingsPanel', () => ({
  default: ({
    onPersistSettings,
    onAutoLoadLastProfileChange,
    onRefreshRecentFiles,
    onClearRecentFiles,
  }: {
    onPersistSettings: (patch: object) => Promise<void>;
    onAutoLoadLastProfileChange: (enabled: boolean) => void;
    onRefreshRecentFiles?: () => void;
    onClearRecentFiles?: () => void;
  }) => (
    <div>
      <button type="button" onClick={() => void onPersistSettings({ log_filter: 'debug' })}>
        persist
      </button>
      <button type="button" onClick={() => onAutoLoadLastProfileChange(true)}>
        auto-load
      </button>
      <button type="button" onClick={() => onRefreshRecentFiles?.()}>
        refresh
      </button>
      <button type="button" onClick={() => onClearRecentFiles?.()}>
        clear
      </button>
    </div>
  ),
}));

vi.mock('@/components/layout/RouteBanner', () => ({
  RouteBanner: () => null,
}));

const DISK_FULL = 'failed to write settings: No space left on device (os error 28)';

describe('SettingsPage save failures', () => {
  const unhandled: unknown[] = [];
  const onUnhandled = (reason: unknown) => {
    unhandled.push(reason);
  };

  beforeEach(() => {
    unhandled.length = 0;
    process.on('unhandledRejection', onUnhandled);
  });

  afterEach(() => {
    process.off('unhandledRejection', onUnhandled);
    vi.restoreAllMocks();
  });

  // YAN-3121: persistSettings reports the failure in the banner and rejects;
  // fire-and-forget controls must not turn that rejection into an unhandled one.
  it.each([
    ['persist', 'persistSettings'],
    ['auto-load', 'handleAutoLoadChange'],
    ['refresh', 'refreshPreferences'],
    ['clear', 'clearRecentFiles'],
  ] as const)('does not leave an unhandled rejection when the %s control fails', async (control, handler) => {
    // Plain functions, not vi.fn: vitest's mock tracks settled results by
    // attaching handlers, which would mark the rejection as handled.
    const calls: Record<string, number> = {};
    const reject = (name: string) => () => {
      calls[name] = (calls[name] ?? 0) + 1;
      return Promise.reject(new Error(DISK_FULL));
    };
    const preferences = {
      settings: DEFAULT_APP_SETTINGS,
      recentFiles: { game_paths: [], trainer_paths: [], dll_paths: [] },
      settingsError: DISK_FULL,
      defaultSteamClientInstallPath: '',
      refreshPreferences: reject('refreshPreferences'),
      persistSettings: reject('persistSettings'),
      handleAutoLoadChange: reject('handleAutoLoadChange'),
      handleSteamGridDbApiKeyChange: reject('handleSteamGridDbApiKeyChange'),
      clearRecentFiles: reject('clearRecentFiles'),
    };
    usePreferencesContextMock.mockReturnValue(preferences);
    const { getByRole } = render(<SettingsPage />);

    expect(getByRole('alert')).toHaveTextContent('No space left on device');
    fireEvent.click(getByRole('button', { name: control }));
    // Unhandled rejections are reported after the microtask queue drains.
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(calls[handler]).toBe(1);
    expect(unhandled).toEqual([]);
  });
});
