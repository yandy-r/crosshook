import { useEffect, useId, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type {
  SteamLibraryGame,
  SteamLibraryImportResult,
  SteamLibraryScanResult,
  SteamLibrarySkipReason,
} from '../types/steam-library';
import { useMigrationReviewFocusTrap } from './migration-review/useMigrationReviewFocusTrap';
import { MODAL_SURFACE_GRID_ROW } from './modalSurfaceGrid';
import '../styles/steam-import.css';

const SKIP_REASON_LABELS: Record<SteamLibrarySkipReason, string> = {
  tool: 'Steam tool or runtime',
  native_linux: 'Native Linux game',
  not_fully_installed: 'Not fully installed',
  invalid_manifest: 'Unreadable manifest',
  duplicate: 'Duplicate install',
};

function plural(count: number, singular: string, pluralForm = `${singular}s`): string {
  return count === 1 ? singular : pluralForm;
}

function isSelectable(game: SteamLibraryGame): boolean {
  return game.existing_profile === null;
}

interface SteamImportModalProps {
  /** Null while scanning or when the scan failed (see `error`). */
  scanResult: SteamLibraryScanResult | null;
  isScanning: boolean;
  isImporting: boolean;
  importResult: SteamLibraryImportResult | null;
  error: string | null;
  onImport: (appIds: string[]) => void;
  onClose: () => void;
}

export function SteamImportModal({
  scanResult,
  isScanning,
  isImporting,
  importResult,
  error,
  onImport,
  onClose,
}: SteamImportModalProps) {
  const handleClose = () => {
    if (!isImporting) {
      onClose();
    }
  };
  const { headingRef, surfaceRef, portalHostRef, isMounted, handleBackdropMouseDown, handleKeyDown } =
    useMigrationReviewFocusTrap(handleClose);
  const titleId = useId();
  const closeButtonRef = useRef<HTMLButtonElement>(null);

  const games = useMemo(() => scanResult?.games ?? [], [scanResult]);
  const skipped = scanResult?.skipped ?? [];
  const diagnostics = scanResult?.diagnostics ?? [];
  const selectableIds = useMemo(() => games.filter(isSelectable).map((game) => game.app_id), [games]);
  const importedCount = games.length - selectableIds.length;

  const [checked, setChecked] = useState<Set<string>>(() => new Set(selectableIds));

  // A finished scan preselects every game that does not have a profile yet.
  useEffect(() => {
    setChecked(new Set(selectableIds));
  }, [selectableIds]);

  const selectedIds = selectableIds.filter((appId) => checked.has(appId));
  const selectedCount = selectedIds.length;
  const allSelected = selectableIds.length > 0 && selectedCount === selectableIds.length;

  // The review controls are replaced while importing and again by the summary or an error,
  // so hand focus to something that survives the swap instead of dropping it to <body>.
  useEffect(() => {
    if (importResult) {
      closeButtonRef.current?.focus();
    } else if (isImporting || error) {
      headingRef.current?.focus();
    }
  }, [importResult, isImporting, error, headingRef]);

  function handleToggleRow(appId: string, isChecked: boolean) {
    setChecked((prev) => {
      const next = new Set(prev);
      if (isChecked) {
        next.add(appId);
      } else {
        next.delete(appId);
      }
      return next;
    });
  }

  if (!isMounted || !portalHostRef.current) {
    return null;
  }

  const gameNameByAppId = new Map(games.map((game) => [game.app_id, game.name]));
  const showReview = !isScanning && !importResult && scanResult !== null;
  const hasNothingFound = games.length === 0 && skipped.length === 0;

  return createPortal(
    <div className="crosshook-modal" role="presentation">
      <div className="crosshook-modal__backdrop" aria-hidden="true" onMouseDown={handleBackdropMouseDown} />
      <div
        ref={surfaceRef}
        className="crosshook-modal__surface crosshook-panel crosshook-focus-scope crosshook-steam-import"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        data-crosshook-focus-root="modal"
        onKeyDown={handleKeyDown}
      >
        <header className="crosshook-modal__header">
          <div className="crosshook-modal__heading-block">
            <div className="crosshook-heading-eyebrow">Library</div>
            <h2 ref={headingRef} id={titleId} className="crosshook-modal__title" tabIndex={-1}>
              Import from Steam
            </h2>
            {showReview && games.length > 0 ? (
              <p className="crosshook-muted crosshook-steam-import__counts">
                {games.length} {plural(games.length, 'game')} found
                {importedCount > 0 ? ` · ${importedCount} already imported` : ''}
              </p>
            ) : null}
          </div>
        </header>

        <div className="crosshook-modal__body" style={{ gridRow: MODAL_SURFACE_GRID_ROW.body }}>
          {isScanning ? (
            <p role="status" aria-live="polite" className="crosshook-muted">
              Scanning Steam libraries&hellip;
            </p>
          ) : null}

          {isImporting ? (
            <p role="status" aria-live="polite">
              Importing {selectedCount} {plural(selectedCount, 'game')}&hellip;
            </p>
          ) : null}

          {!isImporting && error ? (
            <div role="alert" className="crosshook-steam-import__error">
              {error}
            </div>
          ) : null}

          {!isImporting && importResult ? (
            <div role="status" className="crosshook-steam-import__summary">
              <p className="crosshook-steam-import__summary-line">
                Created {importResult.imported.length} {plural(importResult.imported.length, 'profile')}, skipped{' '}
                {importResult.skipped.length}, failed {importResult.failed.length}.
              </p>
              {importResult.imported.length > 0 ? (
                <ul className="crosshook-steam-import__summary-list">
                  {importResult.imported.map((entry) => (
                    <li key={entry.app_id}>
                      {gameNameByAppId.get(entry.app_id) ?? entry.app_id}
                      <span className="crosshook-muted"> as {entry.profile_name}</span>
                    </li>
                  ))}
                </ul>
              ) : null}
              {importResult.failed.length > 0 ? (
                <ul className="crosshook-steam-import__summary-list crosshook-steam-import__summary-list--failed">
                  {importResult.failed.map((failure) => (
                    <li key={failure.app_id}>
                      <strong>{gameNameByAppId.get(failure.app_id) ?? failure.app_id}</strong>: {failure.error}
                    </li>
                  ))}
                </ul>
              ) : null}
            </div>
          ) : null}

          {showReview && !isImporting ? (
            <div className="crosshook-steam-import__review">
              {hasNothingFound ? <p className="crosshook-muted">No installed Steam games were found.</p> : null}
              {!hasNothingFound && games.length === 0 ? (
                <p className="crosshook-muted">No importable Steam games were found.</p>
              ) : null}

              {games.length > 0 ? (
                <>
                  <div className="crosshook-steam-import__toolbar">
                    <span className="crosshook-steam-import__select-count" aria-live="polite">
                      {selectedCount} of {selectableIds.length} selected
                    </span>
                    <div className="crosshook-steam-import__toolbar-actions">
                      <button
                        type="button"
                        className="crosshook-button crosshook-button--ghost crosshook-focus-ring crosshook-nav-target"
                        onClick={() => setChecked(new Set(selectableIds))}
                        disabled={allSelected}
                      >
                        Select all
                      </button>
                      <button
                        type="button"
                        className="crosshook-button crosshook-button--ghost crosshook-focus-ring crosshook-nav-target"
                        onClick={() => setChecked(new Set())}
                        disabled={selectedCount === 0}
                      >
                        Clear all
                      </button>
                    </div>
                  </div>
                  <ul className="crosshook-steam-import__list">
                    {games.map((game) => (
                      <SteamImportRow
                        key={game.app_id}
                        game={game}
                        checked={checked.has(game.app_id)}
                        onToggle={handleToggleRow}
                      />
                    ))}
                  </ul>
                </>
              ) : null}

              {skipped.length > 0 ? (
                <details className="crosshook-steam-import__skipped">
                  <summary className="crosshook-focus-ring crosshook-nav-target" tabIndex={0}>
                    Skipped ({skipped.length})
                  </summary>
                  <ul className="crosshook-steam-import__skipped-list">
                    {skipped.map((app, index) => (
                      // biome-ignore lint/suspicious/noArrayIndexKey: app ids can be empty or repeat, so the index disambiguates
                      <li key={`${app.app_id}:${app.reason}:${index}`}>
                        <strong>{app.name}</strong>
                        <span className="crosshook-muted"> · {SKIP_REASON_LABELS[app.reason]}</span>
                      </li>
                    ))}
                  </ul>
                </details>
              ) : null}

              {diagnostics.length > 0 ? (
                <details className="crosshook-steam-import__skipped">
                  <summary className="crosshook-focus-ring crosshook-nav-target" tabIndex={0}>
                    Diagnostics
                  </summary>
                  <ul className="crosshook-steam-import__skipped-list">
                    {diagnostics.map((diagnostic, index) => (
                      // biome-ignore lint/suspicious/noArrayIndexKey: diagnostics are plain strings and may repeat
                      <li key={index} className="crosshook-muted">
                        {diagnostic}
                      </li>
                    ))}
                  </ul>
                </details>
              ) : null}
            </div>
          ) : null}
        </div>

        <footer className="crosshook-modal__footer" style={{ gridRow: MODAL_SURFACE_GRID_ROW.footer }}>
          <span />
          <div className="crosshook-modal__footer-actions">
            {importResult ? (
              <button
                ref={closeButtonRef}
                type="button"
                className="crosshook-button crosshook-focus-ring crosshook-nav-target crosshook-steam-import__action"
                onClick={onClose}
              >
                Close
              </button>
            ) : (
              <>
                <button
                  type="button"
                  className="crosshook-button crosshook-button--ghost crosshook-focus-ring crosshook-nav-target crosshook-steam-import__action"
                  onClick={handleClose}
                  disabled={isImporting}
                >
                  Cancel
                </button>
                <button
                  type="button"
                  className="crosshook-button crosshook-focus-ring crosshook-nav-target crosshook-steam-import__action"
                  onClick={() => onImport(selectedIds)}
                  disabled={selectedCount === 0 || isImporting || isScanning}
                >
                  {isImporting ? 'Importing…' : `Import ${selectedCount} ${plural(selectedCount, 'game')}`}
                </button>
              </>
            )}
          </div>
        </footer>
      </div>
    </div>,
    portalHostRef.current
  );
}

interface SteamImportRowProps {
  game: SteamLibraryGame;
  checked: boolean;
  onToggle: (appId: string, checked: boolean) => void;
}

function SteamImportRow({ game, checked, onToggle }: SteamImportRowProps) {
  const alreadyImported = game.existing_profile !== null;
  const hasExecutable = game.executable_path !== null;
  const hasProton = game.proton_path !== null;
  const baseId = useId();
  const nameId = `${baseId}-name`;
  const detailIds = `${baseId}-app-id ${baseId}-${alreadyImported ? 'imported' : 'status'}`;

  return (
    <li className="crosshook-steam-import__row">
      <label
        className={`crosshook-steam-import__row-label crosshook-focus-ring crosshook-nav-target${
          alreadyImported ? ' crosshook-steam-import__row-label--disabled' : ''
        }`}
      >
        <input
          type="checkbox"
          checked={!alreadyImported && checked}
          disabled={alreadyImported}
          onChange={(event) => onToggle(game.app_id, event.target.checked)}
          aria-labelledby={nameId}
          aria-describedby={detailIds}
        />
        <span className="crosshook-steam-import__row-main">
          <span id={nameId} className="crosshook-steam-import__row-name">
            {game.name}
          </span>
          <span id={`${baseId}-app-id`} className="crosshook-muted crosshook-steam-import__row-meta">
            App ID {game.app_id}
          </span>
          {alreadyImported ? (
            <span id={`${baseId}-imported`} className="crosshook-muted crosshook-steam-import__row-meta">
              Already imported as {game.existing_profile}
            </span>
          ) : (
            <span id={`${baseId}-status`} className="crosshook-steam-import__row-status">
              <span
                className={`crosshook-steam-import__status crosshook-steam-import__status--${hasExecutable ? 'ok' : 'warn'}`}
              >
                {hasExecutable ? 'Executable detected' : 'Executable needs selection'}
              </span>
              <span
                className={`crosshook-steam-import__status crosshook-steam-import__status--${hasProton ? 'ok' : 'warn'}`}
              >
                {hasProton ? 'Proton found' : 'Proton not found'}
              </span>
            </span>
          )}
        </span>
      </label>
    </li>
  );
}

export default SteamImportModal;
