import { screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PreferencesProvider, usePreferencesContext } from '@/context/PreferencesContext';
import { renderWithMocks } from '@/test/render';
import { DEFAULT_APP_SETTINGS } from '@/types/settings';

vi.mock('@/lib/ipc', async () => {
  const { mockCallCommand } = await import('@/test/render');
  return { callCommand: mockCallCommand };
});

const DISK_FULL = 'failed to write settings: No space left on device (os error 28)';

function PersistProbe({ reportInSettings }: { reportInSettings?: boolean }) {
  const { persistSettings, settingsError, settings } = usePreferencesContext();
  const [outcome, setOutcome] = useState('');
  return (
    <div>
      <span data-testid="settings-error">{settingsError ?? ''}</span>
      <span data-testid="outcome">{outcome}</span>
      <span data-testid="offline-mode">{String(settings.offline_mode)}</span>
      <button
        type="button"
        data-testid="persist"
        onClick={() =>
          void persistSettings({ offline_mode: true }, { reportInSettings }).then(
            () => setOutcome('resolved'),
            () => setOutcome('rejected')
          )
        }
      >
        persist
      </button>
    </div>
  );
}

function renderProbe(
  settingsSave: () => Promise<unknown>,
  { reportInSettings, settingsLoad }: { reportInSettings?: boolean; settingsLoad?: () => Promise<unknown> } = {}
) {
  return renderWithMocks(
    <PreferencesProvider>
      <PersistProbe reportInSettings={reportInSettings} />
    </PreferencesProvider>,
    { handlerOverrides: { settings_save: settingsSave, ...(settingsLoad ? { settings_load: settingsLoad } : {}) } }
  );
}

describe('PreferencesContext persistSettings errors', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  // YAN-1005: a full disk made every Settings control except auto-load fail
  // silently; the shared settings error banner must report the failed save.
  it('reports a failed settings_save in settingsError and still rejects', async () => {
    const user = userEvent.setup();
    renderProbe(async () => {
      throw new Error(DISK_FULL);
    });

    await user.click(screen.getByTestId('persist'));

    await waitFor(() => {
      expect(screen.getByTestId('settings-error')).toHaveTextContent('No space left on device');
    });
    expect(screen.getByTestId('outcome')).toHaveTextContent('rejected');
  });

  it('clears settingsError after a later save succeeds', async () => {
    const user = userEvent.setup();
    let fail = true;
    renderProbe(async () => {
      if (fail) {
        throw new Error(DISK_FULL);
      }
      return null;
    });

    await user.click(screen.getByTestId('persist'));
    await waitFor(() => {
      expect(screen.getByTestId('settings-error')).not.toBeEmptyDOMElement();
    });

    fail = false;
    await user.click(screen.getByTestId('persist'));
    await waitFor(() => {
      expect(screen.getByTestId('settings-error')).toBeEmptyDOMElement();
    });
    expect(screen.getByTestId('outcome')).toHaveTextContent('resolved');
  });

  // YAN-3121: callers that report the failure themselves (the Discovery consent
  // dialog) must not leave a stale error for the next Settings visit.
  it('keeps a failed save out of settingsError when reportInSettings is false, and still rejects', async () => {
    const user = userEvent.setup();
    renderProbe(
      async () => {
        throw new Error(DISK_FULL);
      },
      { reportInSettings: false }
    );

    await user.click(screen.getByTestId('persist'));

    await waitFor(() => {
      expect(screen.getByTestId('outcome')).toHaveTextContent('rejected');
    });
    expect(screen.getByTestId('settings-error')).toBeEmptyDOMElement();
  });

  // YAN-3121: the save went through; only the post-save reload failed.
  it('resolves and keeps the saved values when only the post-save settings_load fails', async () => {
    const user = userEvent.setup();
    vi.spyOn(console, 'error').mockImplementation(() => {});
    let loadCalls = 0;
    renderProbe(async () => null, {
      settingsLoad: async () => {
        loadCalls += 1;
        if (loadCalls > 1) {
          throw new Error('failed to read settings');
        }
        return structuredClone(DEFAULT_APP_SETTINGS);
      },
    });
    await waitFor(() => {
      expect(loadCalls).toBe(1);
    });

    await user.click(screen.getByTestId('persist'));

    await waitFor(() => {
      expect(screen.getByTestId('outcome')).toHaveTextContent('resolved');
    });
    expect(screen.getByTestId('offline-mode')).toHaveTextContent('true');
    expect(screen.getByTestId('settings-error')).toHaveTextContent('Settings were saved, but reloading them failed');
  });
});
