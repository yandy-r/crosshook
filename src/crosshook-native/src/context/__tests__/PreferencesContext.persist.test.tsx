import { screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PreferencesProvider, usePreferencesContext } from '@/context/PreferencesContext';
import { renderWithMocks } from '@/test/render';

vi.mock('@/lib/ipc', async () => {
  const { mockCallCommand } = await import('@/test/render');
  return { callCommand: mockCallCommand };
});

const DISK_FULL = 'failed to write settings: No space left on device (os error 28)';

function PersistProbe() {
  const { persistSettings, settingsError } = usePreferencesContext();
  const [outcome, setOutcome] = useState('');
  return (
    <div>
      <span data-testid="settings-error">{settingsError ?? ''}</span>
      <span data-testid="outcome">{outcome}</span>
      <button
        type="button"
        data-testid="persist"
        onClick={() =>
          void persistSettings({ offline_mode: true }).then(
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

function renderProbe(settingsSave: () => Promise<unknown>) {
  return renderWithMocks(
    <PreferencesProvider>
      <PersistProbe />
    </PreferencesProvider>,
    { handlerOverrides: { settings_save: settingsSave } }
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
});
