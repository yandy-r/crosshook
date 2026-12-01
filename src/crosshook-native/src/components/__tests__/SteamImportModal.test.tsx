import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import type { SteamLibraryGame, SteamLibraryImportResult, SteamLibraryScanResult } from '../../types/steam-library';
import { SteamImportModal } from '../SteamImportModal';

function makeGame(appId: string, name: string, overrides: Partial<SteamLibraryGame> = {}): SteamLibraryGame {
  return {
    app_id: appId,
    name,
    install_dir: `/steam/steamapps/common/${name}`,
    library_path: '/steam',
    compatdata_path: `/steam/steamapps/compatdata/${appId}`,
    proton_path: '/steam/steamapps/common/Proton/proton',
    executable_path: `/steam/steamapps/common/${name}/${name}.exe`,
    existing_profile: null,
    ...overrides,
  };
}

const scanResult: SteamLibraryScanResult = {
  games: [
    makeGame('10', 'Alpha'),
    makeGame('20', 'Beta', { executable_path: null }),
    makeGame('30', 'Gamma', { existing_profile: 'gamma-profile' }),
    makeGame('40', 'Delta', { proton_path: null }),
  ],
  skipped: [
    { app_id: '50', name: 'Redist', reason: 'tool' },
    { app_id: '60', name: 'Penguin', reason: 'native_linux' },
    { app_id: '70', name: 'Half', reason: 'not_fully_installed' },
    { app_id: '80', name: 'Broken', reason: 'invalid_manifest' },
    { app_id: '90', name: 'Twin', reason: 'duplicate' },
  ],
  diagnostics: [],
};

interface RenderOptions {
  scanResult?: SteamLibraryScanResult | null;
  isScanning?: boolean;
  isImporting?: boolean;
  importResult?: SteamLibraryImportResult | null;
  error?: string | null;
  onImport?: (appIds: string[]) => void;
  onClose?: () => void;
}

function renderModal(options: RenderOptions = {}) {
  const props = {
    scanResult: options.scanResult === undefined ? scanResult : options.scanResult,
    isScanning: options.isScanning ?? false,
    isImporting: options.isImporting ?? false,
    importResult: options.importResult ?? null,
    error: options.error ?? null,
    onImport: options.onImport ?? vi.fn(),
    onClose: options.onClose ?? vi.fn(),
  };
  return { ...render(<SteamImportModal {...props} />), props };
}

describe('SteamImportModal', () => {
  it('shows a scanning state while the scan is in flight', async () => {
    renderModal({ scanResult: null, isScanning: true });
    expect(await screen.findByText(/Scanning Steam libraries/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Import 0 games' })).toBeDisabled();
  });

  it('preselects games without a profile and disables already-imported rows', async () => {
    renderModal();

    expect(await screen.findByRole('checkbox', { name: 'Alpha' })).toBeChecked();
    expect(screen.getByRole('checkbox', { name: 'Beta' })).toBeChecked();
    expect(screen.getByRole('checkbox', { name: 'Delta' })).toBeChecked();
    const imported = screen.getByRole('checkbox', { name: 'Gamma' });
    expect(imported).not.toBeChecked();
    expect(imported).toBeDisabled();
    expect(screen.getByText('Already imported as gamma-profile')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Import 3 games' })).toBeEnabled();
    expect(screen.getByText('4 games found · 1 already imported')).toBeInTheDocument();
  });

  it('shows App ID, executable and Proton status per row', async () => {
    renderModal();

    await screen.findByRole('checkbox', { name: 'Alpha' });
    expect(screen.getByText('App ID 10')).toBeInTheDocument();
    expect(screen.getAllByText('Executable detected')).toHaveLength(2);
    expect(screen.getByText('Executable needs selection')).toBeInTheDocument();
    expect(screen.getAllByText('Proton found')).toHaveLength(2);
    expect(screen.getByText('Proton not found')).toBeInTheDocument();
  });

  it('clears and re-selects all importable games, disabling Import at zero', async () => {
    const user = userEvent.setup();
    renderModal();

    await screen.findByRole('checkbox', { name: 'Alpha' });
    await user.click(screen.getByRole('button', { name: 'Clear all' }));
    expect(screen.getByRole('checkbox', { name: 'Alpha' })).not.toBeChecked();
    expect(screen.getByRole('button', { name: 'Import 0 games' })).toBeDisabled();

    await user.click(screen.getByRole('button', { name: 'Select all' }));
    expect(screen.getByRole('checkbox', { name: 'Alpha' })).toBeChecked();
    expect(screen.getByRole('checkbox', { name: 'Gamma' })).not.toBeChecked();
    expect(screen.getByRole('button', { name: 'Import 3 games' })).toBeEnabled();
  });

  it('imports only the checked app ids', async () => {
    const user = userEvent.setup();
    const onImport = vi.fn();
    renderModal({ onImport });

    await user.click(await screen.findByRole('checkbox', { name: 'Beta' }));
    expect(screen.getByRole('button', { name: 'Import 2 games' })).toBeEnabled();
    await user.click(screen.getByRole('button', { name: 'Import 2 games' }));

    expect(onImport).toHaveBeenCalledWith(['10', '40']);
  });

  it('singularizes the import button for one game', async () => {
    const user = userEvent.setup();
    renderModal({ scanResult: { games: [makeGame('10', 'Alpha')], skipped: [], diagnostics: [] } });

    expect(await screen.findByRole('button', { name: 'Import 1 game' })).toBeEnabled();
    await user.click(screen.getByRole('checkbox', { name: 'Alpha' }));
    expect(screen.getByRole('button', { name: 'Import 0 games' })).toBeDisabled();
  });

  it('shows the empty message and collapsed diagnostics when no library is found', async () => {
    renderModal({ scanResult: { games: [], skipped: [], diagnostics: ['Steam root missing'] } });

    expect(await screen.findByText('No installed Steam games were found.')).toBeInTheDocument();
    const details = screen.getByText('Diagnostics').closest('details');
    expect(details).not.toHaveAttribute('open');
    expect(within(details as HTMLElement).getByText('Steam root missing')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Import 0 games' })).toBeDisabled();
  });

  it('lists skipped apps with human-readable reasons in a collapsed section', async () => {
    renderModal();

    const summary = await screen.findByText('Skipped (5)');
    const details = summary.closest('details') as HTMLElement;
    expect(details).not.toHaveAttribute('open');
    for (const label of [
      'Steam tool or runtime',
      'Native Linux game',
      'Not fully installed',
      'Unreadable manifest',
      'Duplicate install',
    ]) {
      expect(within(details).getByText(new RegExp(label))).toBeInTheDocument();
    }
  });

  it('shows the import summary with failures and a Close button', async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    renderModal({
      onClose,
      importResult: {
        imported: [{ app_id: '10', profile_name: 'alpha' }],
        skipped: [{ app_id: '20', reason: 'already_imported' }],
        failed: [{ app_id: '40', error: 'disk full' }],
      },
    });

    expect(await screen.findByText('Created 1 profile, skipped 1, failed 1.')).toBeInTheDocument();
    expect(screen.getByText(/disk full/)).toBeInTheDocument();
    expect(screen.getByText('Delta')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Import \d/ })).not.toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Close' }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('renders scan and import errors as an alert', async () => {
    const { rerender, props } = renderModal({ scanResult: null, error: 'scan failed' });
    expect(await screen.findByRole('alert')).toHaveTextContent('scan failed');

    rerender(<SteamImportModal {...props} scanResult={scanResult} error="import failed" />);
    expect(screen.getByRole('alert')).toHaveTextContent('import failed');
    expect(screen.getByRole('checkbox', { name: 'Alpha' })).toBeInTheDocument();
  });

  it('closes on Escape and from Cancel', async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    renderModal({ onClose });

    const dialog = await screen.findByRole('dialog', { name: 'Import from Steam' });
    await waitFor(() => expect(dialog).toContainElement(document.activeElement as HTMLElement));
    await user.keyboard('{Escape}');
    expect(onClose).toHaveBeenCalledTimes(1);

    await user.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it('ignores close requests and disables actions while importing', async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    renderModal({ onClose, isImporting: true });

    expect(await screen.findByText(/Importing 3 games/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Cancel' })).toBeDisabled();
    expect(screen.getByRole('button', { name: /Importing/ })).toBeDisabled();
    await waitFor(() => expect(screen.getByRole('dialog')).toContainElement(document.activeElement as HTMLElement));
    await user.keyboard('{Escape}');
    expect(onClose).not.toHaveBeenCalled();
  });

  it('describes each row with its App ID, status, and existing profile', async () => {
    renderModal();

    const alpha = await screen.findByRole('checkbox', { name: 'Alpha' });
    expect(alpha).toHaveAccessibleDescription('App ID 10 Executable detected Proton found');
    expect(screen.getByRole('checkbox', { name: 'Beta' })).toHaveAccessibleDescription(
      expect.stringContaining('Executable needs selection')
    );
    expect(screen.getByRole('checkbox', { name: 'Gamma' })).toHaveAccessibleDescription(
      'App ID 30 Already imported as gamma-profile'
    );
  });

  it('renders skipped apps and diagnostics that share ids or text without key warnings', async () => {
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    try {
      renderModal({
        scanResult: {
          games: [],
          skipped: [
            { app_id: '', name: 'First', reason: 'invalid_manifest' },
            { app_id: '', name: 'Second', reason: 'invalid_manifest' },
            { app_id: '5', name: 'Third', reason: 'tool' },
            { app_id: '5', name: 'Fourth', reason: 'tool' },
          ],
          diagnostics: ['same line', 'same line'],
        },
      });

      expect(await screen.findByText('Skipped (4)')).toBeInTheDocument();
      for (const name of ['First', 'Second', 'Third', 'Fourth']) {
        expect(screen.getByText(name)).toBeInTheDocument();
      }
      expect(screen.getAllByText('same line')).toHaveLength(2);
      expect(consoleError).not.toHaveBeenCalled();
    } finally {
      consoleError.mockRestore();
    }
  });

  it('moves focus into the dialog when importing starts, fails, and finishes', async () => {
    const { rerender, props } = renderModal();
    const dialog = await screen.findByRole('dialog', { name: 'Import from Steam' });
    const heading = screen.getByRole('heading', { name: 'Import from Steam' });

    rerender(<SteamImportModal {...props} isImporting />);
    await waitFor(() => expect(heading).toHaveFocus());

    rerender(<SteamImportModal {...props} error="import failed" />);
    await waitFor(() => expect(heading).toHaveFocus());

    rerender(
      <SteamImportModal
        {...props}
        importResult={{ imported: [{ app_id: '10', profile_name: 'alpha' }], skipped: [], failed: [] }}
      />
    );
    const close = screen.getByRole('button', { name: 'Close' });
    await waitFor(() => expect(close).toHaveFocus());
    expect(dialog).toContainElement(document.activeElement as HTMLElement);
  });

  it('resets the selection when a new scan result arrives', async () => {
    const user = userEvent.setup();
    const { rerender, props } = renderModal();

    await user.click(await screen.findByRole('checkbox', { name: 'Alpha' }));
    expect(screen.getByRole('checkbox', { name: 'Alpha' })).not.toBeChecked();

    rerender(
      <SteamImportModal
        {...props}
        scanResult={{
          ...scanResult,
          games: [makeGame('10', 'Alpha'), makeGame('30', 'Gamma'), makeGame('99', 'Omega')],
        }}
      />
    );

    expect(screen.getByRole('checkbox', { name: 'Alpha' })).toBeChecked();
    expect(screen.getByRole('checkbox', { name: 'Gamma' })).toBeChecked();
    expect(screen.getByRole('checkbox', { name: 'Omega' })).toBeChecked();
    expect(screen.getByRole('button', { name: 'Import 3 games' })).toBeEnabled();
  });

  it('closes on a backdrop press unless an import is running', async () => {
    const onClose = vi.fn();
    const { rerender, props } = renderModal({ onClose, isImporting: true });
    await screen.findByRole('dialog');

    const backdrop = document.querySelector('.crosshook-modal__backdrop') as HTMLElement;
    fireEvent.mouseDown(backdrop);
    expect(onClose).not.toHaveBeenCalled();

    rerender(<SteamImportModal {...props} isImporting={false} />);
    fireEvent.mouseDown(document.querySelector('.crosshook-modal__backdrop') as HTMLElement);
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
