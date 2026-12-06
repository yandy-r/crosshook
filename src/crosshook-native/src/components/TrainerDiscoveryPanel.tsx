import { useCallback, useEffect, useRef, useState } from 'react';
import { formatInvokeError } from '@/hooks/profile/formatInvokeError';
import { usePreferencesContext } from '../context/PreferencesContext';
import { useCommunityCatalog } from '../hooks/useCommunityCatalog';
import { useExternalTrainerSearch } from '../hooks/useExternalTrainerSearch';
import { useImportCommunityProfile } from '../hooks/useImportCommunityProfile';
import type { CatalogEntry } from '../types/discovery';
import { CatalogLaunchReviewDialog } from './community-import/CatalogLaunchReviewDialog';
import { type LaunchSettingsEntry, launchSettingsReview } from './community-import/launch-settings';
import { catalogEntryKey, DiscoveryCatalogSection } from './discovery/DiscoveryCatalogSection';
import { ExternalResultsSection } from './ExternalResultsSection';
import { DashboardPanelSection } from './layout/DashboardPanelSection';

interface TrainerDiscoveryPanelProps {
  initialQuery?: string;
}

interface PendingCatalogImport {
  entry: CatalogEntry;
  revision: string;
  settings: LaunchSettingsEntry[];
  trigger: HTMLButtonElement;
}

function restoreImportFocus(trigger: HTMLButtonElement) {
  requestAnimationFrame(() => {
    if (document.activeElement === document.body) trigger.focus({ preventScroll: true });
  });
}

// ---------------------------------------------------------------------------
// ConsentDialog
// ---------------------------------------------------------------------------

interface ConsentDialogProps {
  error: string | null;
  onAccept: () => void;
  onCancel: () => void;
}

function ConsentDialog({ error, onAccept, onCancel }: ConsentDialogProps) {
  return (
    <div
      className="crosshook-discovery-consent"
      role="dialog"
      aria-modal="true"
      aria-labelledby="discovery-consent-title"
    >
      <h3 id="discovery-consent-title" className="crosshook-discovery-consent__title">
        Trainer Discovery
      </h3>
      <div className="crosshook-discovery-consent__body">
        <p>
          Trainer Discovery links to external community sources. CrossHook does <strong>not</strong> host, distribute,
          or endorse any trainers or third-party content.
        </p>
        <p>
          You are solely responsible for ensuring compliance with applicable laws and the terms of service for any game
          you use a trainer with. Using trainers in online games may violate those games&apos; terms of service and
          result in account bans or other penalties.
        </p>
        <p>By enabling Trainer Discovery you acknowledge that you have read and understood the above.</p>
      </div>
      {error && (
        <div className="crosshook-error-banner crosshook-error-banner--section" role="alert">
          {error}
        </div>
      )}
      <div className="crosshook-discovery-consent__actions">
        <button type="button" className="crosshook-button crosshook-button--secondary" onClick={onCancel}>
          Cancel
        </button>
        <button type="button" className="crosshook-button" onClick={onAccept}>
          I Understand
        </button>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// TrainerDiscoveryPanel
// ---------------------------------------------------------------------------

export function TrainerDiscoveryPanel({ initialQuery = '' }: TrainerDiscoveryPanelProps) {
  const { importCommunityProfile, prepareCatalogImport } = useImportCommunityProfile();
  const { settings, persistSettings } = usePreferencesContext();
  const [importingKey, setImportingKey] = useState<string | null>(null);
  const [importError, setImportError] = useState<string | null>(null);
  const [importNotice, setImportNotice] = useState<string | null>(null);
  const [pendingImport, setPendingImport] = useState<PendingCatalogImport | null>(null);
  const [pendingConsent, setPendingConsent] = useState(false);
  const [consentError, setConsentError] = useState<string | null>(null);

  const catalog = useCommunityCatalog({ enabled: settings.discovery_enabled });
  const externalSearch = useExternalTrainerSearch(settings.discovery_enabled ? catalog.searchText : '');

  const initialQueryAppliedRef = useRef(false);
  const { setSearchText } = catalog;
  useEffect(() => {
    if (initialQueryAppliedRef.current) {
      return;
    }
    initialQueryAppliedRef.current = true;
    if (initialQuery.trim().length > 0) {
      setSearchText(initialQuery);
    }
  }, [initialQuery, setSearchText]);

  // Show consent dialog if feature is disabled
  const showConsent = !settings.discovery_enabled && pendingConsent;

  // Only the latest consent attempt may settle the dialog; Cancel or a new
  // attempt makes an in-flight save stale.
  const consentRequestRef = useRef(0);

  const handleEnableClick = useCallback(() => {
    consentRequestRef.current += 1;
    setConsentError(null);
    setPendingConsent(true);
  }, []);

  const handleConsentAccept = useCallback(() => {
    const request = ++consentRequestRef.current;
    const isCurrent = () => request === consentRequestRef.current;
    setConsentError(null);
    // The dialog reports a failed save itself and stays open, so keep it out of
    // the shared Settings banner.
    void persistSettings({ discovery_enabled: true }, { reportInSettings: false }).then(
      () => {
        if (isCurrent()) {
          setPendingConsent(false);
        }
      },
      (error: unknown) => {
        if (isCurrent()) {
          setConsentError(formatInvokeError(error));
        }
      }
    );
  }, [persistSettings]);

  const handleConsentCancel = useCallback(() => {
    consentRequestRef.current += 1;
    setConsentError(null);
    setPendingConsent(false);
  }, []);

  // Overlapping imports from different cards: only the latest request may
  // update the notice/error or clear the importing state.
  const importRequestRef = useRef(0);

  const saveImport = useCallback(
    async (entry: CatalogEntry, revision: string, request: number, trigger: HTMLButtonElement) => {
      const isCurrent = () => request === importRequestRef.current;
      setImportingKey(catalogEntryKey(entry));

      try {
        const result = await importCommunityProfile(entry.manifestPath, revision);
        if (isCurrent()) {
          setImportNotice(`Imported profile "${result.profile_name}" for ${entry.gameName ?? entry.relativePath}.`);
        }
      } catch (err) {
        if (isCurrent()) {
          setImportError(formatInvokeError(err));
        }
      } finally {
        if (isCurrent()) {
          setImportingKey(null);
          restoreImportFocus(trigger);
        }
      }
    },
    [importCommunityProfile]
  );

  async function handleImport(entry: CatalogEntry, trigger: HTMLButtonElement) {
    const request = ++importRequestRef.current;
    setImportError(null);
    setImportNotice(null);
    setImportingKey(catalogEntryKey(entry));
    try {
      const preview = await prepareCatalogImport(entry.manifestPath);
      if (request !== importRequestRef.current) return;
      const entries = launchSettingsReview(preview.profile, 'catalog');
      if (entries.length) {
        setImportingKey(null);
        setPendingImport({ entry, revision: preview.revision, settings: entries, trigger });
      } else {
        await saveImport(entry, preview.revision, request, trigger);
      }
    } catch (error) {
      if (request !== importRequestRef.current) return;
      setImportError(formatInvokeError(error));
      setImportingKey(null);
      restoreImportFocus(trigger);
    }
  }

  return (
    <div className="crosshook-discovery-panel">
      <DashboardPanelSection
        eyebrow="Community"
        title="Trainer Discovery"
        summary="Browse community trainer sources. CrossHook does not host, distribute, or endorse any trainers or third-party content."
        titleAs="h2"
      >
        {!settings.discovery_enabled && !pendingConsent && (
          <div className="crosshook-discovery-panel__gate">
            <p className="crosshook-muted">
              Trainer Discovery is disabled. Enable it to search community trainer sources.
            </p>
            <button type="button" className="crosshook-button" onClick={handleEnableClick}>
              Enable Trainer Discovery
            </button>
          </div>
        )}

        {showConsent && (
          <ConsentDialog error={consentError} onAccept={handleConsentAccept} onCancel={handleConsentCancel} />
        )}
      </DashboardPanelSection>

      {settings.discovery_enabled && (
        <>
          {importNotice && (
            <div className="crosshook-warning-banner crosshook-warning-banner--section" role="status">
              {importNotice}
            </div>
          )}
          {importError && (
            <div className="crosshook-error-banner crosshook-error-banner--section" role="alert">
              {importError}
            </div>
          )}

          <DiscoveryCatalogSection
            catalog={catalog}
            importingKey={importingKey}
            onImport={(entry, trigger) => {
              void handleImport(entry, trigger);
            }}
          />

          {pendingImport && (
            <CatalogLaunchReviewDialog
              entries={pendingImport.settings}
              onCancel={() => {
                const { trigger } = pendingImport;
                setPendingImport(null);
                restoreImportFocus(trigger);
              }}
              onConfirm={() => {
                setPendingImport(null);
                void saveImport(
                  pendingImport.entry,
                  pendingImport.revision,
                  importRequestRef.current,
                  pendingImport.trigger
                );
              }}
            />
          )}

          <DashboardPanelSection
            eyebrow="Online"
            title="External results"
            summary="Online trainer results for your query from configured external sources."
            titleAs="h2"
          >
            <ExternalResultsSection
              data={externalSearch.data}
              loading={externalSearch.loading}
              error={externalSearch.error}
              onRetry={() => {
                void externalSearch.search(true);
              }}
            />
          </DashboardPanelSection>
        </>
      )}
    </div>
  );
}

export default TrainerDiscoveryPanel;
