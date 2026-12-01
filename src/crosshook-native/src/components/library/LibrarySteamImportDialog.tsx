import { SteamImportModal } from '../SteamImportModal';
import type { useSteamImportFlow } from './useSteamImportFlow';

interface LibrarySteamImportDialogProps {
  flow: ReturnType<typeof useSteamImportFlow>;
}

/** Renders the Steam import dialog while the flow is open. */
export function LibrarySteamImportDialog({ flow }: LibrarySteamImportDialogProps) {
  if (!flow.open) {
    return null;
  }
  return (
    <SteamImportModal
      scanResult={flow.scanResult}
      isScanning={flow.scanning}
      isImporting={flow.importing}
      importResult={flow.importResult}
      error={flow.error}
      onImport={(appIds) => void flow.importSelected(appIds)}
      onClose={flow.close}
    />
  );
}

export default LibrarySteamImportDialog;
