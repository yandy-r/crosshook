import { useId, useRef } from 'react';
import { createPortal } from 'react-dom';
import { useFocusTrap } from '@/hooks/useFocusTrap';
import {
  LAUNCH_SETTINGS_REVIEW_DESCRIPTION,
  LAUNCH_SETTINGS_REVIEW_TITLE,
  LaunchSettingsReview,
} from './LaunchSettingsReview';
import type { LaunchSettingsEntry } from './launch-settings';

interface CatalogLaunchReviewDialogProps {
  entries: LaunchSettingsEntry[];
  onCancel: () => void;
  onConfirm: () => void;
}

export function CatalogLaunchReviewDialog({ entries, onCancel, onConfirm }: CatalogLaunchReviewDialogProps) {
  const titleId = useId();
  const descriptionId = useId();
  const panelRef = useRef<HTMLDivElement>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);
  const { handleKeyDown } = useFocusTrap({ open: true, panelRef, initialFocusRef: cancelRef, onClose: onCancel });

  return createPortal(
    <div className="crosshook-modal" role="presentation">
      <div className="crosshook-modal__backdrop" aria-hidden="true" />
      <div
        ref={panelRef}
        className="crosshook-modal__surface crosshook-panel crosshook-focus-scope crosshook-catalog-launch-review"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={descriptionId}
        data-crosshook-focus-root="modal"
        onKeyDown={handleKeyDown}
      >
        <header className="crosshook-modal__header">
          <div className="crosshook-modal__heading-block">
            <h2 id={titleId} className="crosshook-modal__title">
              {LAUNCH_SETTINGS_REVIEW_TITLE}
            </h2>
            <p id={descriptionId} className="crosshook-modal__description">
              {LAUNCH_SETTINGS_REVIEW_DESCRIPTION}
            </p>
          </div>
        </header>
        {/* biome-ignore lint/a11y/noNoninteractiveTabindex: keyboard users need to scroll the settings in WebKitGTK. */}
        <section className="crosshook-modal__body" aria-label="Proposed launch settings" tabIndex={0}>
          <LaunchSettingsReview entries={entries} />
        </section>
        <footer className="crosshook-modal__footer">
          <div className="crosshook-modal__footer-actions">
            <button
              ref={cancelRef}
              type="button"
              className="crosshook-button crosshook-button--secondary"
              data-crosshook-modal-close
              onClick={onCancel}
            >
              Cancel
            </button>
            <button type="button" className="crosshook-button" onClick={onConfirm}>
              Confirm &amp; Import
            </button>
          </div>
        </footer>
      </div>
    </div>,
    document.body
  );
}
