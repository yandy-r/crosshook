import { useCallback, useEffect, useRef, useState } from 'react';
import { open as openUrl } from '@/lib/plugin-stubs/shell';
import type { ReadinessCheckResult, SteamDeckCaveats, UmuInstallGuidance } from '../../types/onboarding';
import { copyToClipboard } from '../../utils/clipboard';
import { HostToolsReadinessSection } from '../ReadinessChecklist';
import { resolveCheckColor, resolveCheckIcon } from './checkBadges';
import type { WizardValidationResult } from './wizardValidation';

interface WizardReviewSummaryProps {
  validation: WizardValidationResult;
  readinessResult: ReadinessCheckResult | null;
  checkError: string | null;
  /** Actionable umu install guidance; non-null only for Flatpak + missing umu-run. */
  umuInstallGuidance?: UmuInstallGuidance | null;
  /** Called when the user clicks "Dismiss reminder". Must persist dismissal via parent/hook. */
  onDismissUmuInstallNag?: () => void;
  /** Steam Deck caveats; non-null only when running on a Steam Deck. */
  steamDeckCaveats?: SteamDeckCaveats | null;
  /** Called when the user dismisses Steam Deck caveats. Must persist dismissal via parent/hook. */
  onDismissSteamDeckCaveats?: () => void;
  /** Per-tool readiness nag (host catalog tools). */
  onDismissReadinessNag?: (toolId: string) => void;
}

/**
 * Review-step summary for the onboarding wizard.
 *
 * Renders three blocks:
 * 1. **Required Fields** — one row per `WizardRequiredField`, annotated with a
 *    satisfied / missing badge.
 * 2. **System Checks** — the most recent `runChecks()` result using the shared
 *    `resolveCheckIcon` / `resolveCheckColor` helpers. When no result has been
 *    captured yet the user is prompted to run them.
 *    When `umuInstallGuidance` is present (Flatpak + missing umu-run), a
 *    contextual guidance row is appended with copy-command, open-docs, and
 *    dismiss-reminder actions.
 * 3. **Tip** — a one-liner nudging the user to Back or Save from any step.
 *
 * The component is pure regarding backend calls: clipboard writes use the
 * shared `copyToClipboard` helper; external URL opening uses the existing `shell.open`
 * stub; dismissal is delegated to `onDismissUmuInstallNag`.
 */
export function WizardReviewSummary({
  validation,
  readinessResult,
  checkError,
  umuInstallGuidance,
  onDismissUmuInstallNag,
  steamDeckCaveats,
  onDismissSteamDeckCaveats,
  onDismissReadinessNag,
}: WizardReviewSummaryProps) {
  const [copied, setCopied] = useState(false);
  const [copyFailed, setCopyFailed] = useState(false);
  const copyResetTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    return () => {
      if (copyResetTimerRef.current !== null) {
        clearTimeout(copyResetTimerRef.current);
      }
    };
  }, []);

  const handleCopyCommand = useCallback(async () => {
    if (!umuInstallGuidance) return;
    setCopyFailed(false);
    let succeeded = true;
    try {
      await copyToClipboard(umuInstallGuidance.install_command);
    } catch {
      succeeded = false;
    }

    if (copyResetTimerRef.current !== null) {
      clearTimeout(copyResetTimerRef.current);
      copyResetTimerRef.current = null;
    }
    setCopied(succeeded);
    setCopyFailed(!succeeded);
    if (succeeded) {
      copyResetTimerRef.current = setTimeout(() => {
        copyResetTimerRef.current = null;
        setCopied(false);
      }, 2000);
    }
  }, [umuInstallGuidance]);

  const handleOpenDocs = useCallback(() => {
    if (!umuInstallGuidance) return;
    void openUrl(umuInstallGuidance.docs_url).catch((err) => {
      console.error('Failed to open umu-launcher install docs', err);
    });
  }, [umuInstallGuidance]);

  return (
    <div className="crosshook-onboarding-wizard__review-summary" aria-live="polite">
      <section aria-label="Required fields">
        <div className="crosshook-install-section-title">Required Fields</div>
        <ul className="crosshook-onboarding-wizard__review-list">
          {validation.fields.map((field) => {
            const badgeClass = field.isSatisfied
              ? 'crosshook-onboarding-wizard__required-badge--ok'
              : 'crosshook-onboarding-wizard__required-badge--missing';
            const glyph = field.isSatisfied ? '\u2713' : '\u2717';
            const label = field.isSatisfied ? 'Ready' : 'Missing';
            return (
              <li
                key={field.id}
                id={`wizard-review-field-${field.id}`}
                className="crosshook-onboarding-wizard__review-row"
              >
                <span
                  className={`crosshook-onboarding-wizard__required-badge ${badgeClass}`}
                  role="img"
                  aria-label={label}
                >
                  <span aria-hidden="true">{glyph}</span>
                </span>
                <span className="crosshook-onboarding-wizard__review-label">{field.label}</span>
              </li>
            );
          })}
        </ul>
      </section>

      <section aria-label="System checks" style={{ marginTop: 16 }}>
        <div className="crosshook-install-section-title">System Checks</div>
        {checkError ? (
          <p className="crosshook-danger" role="alert">
            {checkError}
          </p>
        ) : null}
        {readinessResult === null ? (
          <p className="crosshook-help-text">
            Click <strong>Run Checks</strong> to verify your environment before saving.
          </p>
        ) : (
          <>
            <p className="crosshook-help-text">
              {readinessResult.critical_failures === 0
                ? 'All checks passed.'
                : `${readinessResult.critical_failures} issue(s) found.`}
            </p>
            <ul className="crosshook-onboarding-wizard__review-list">
              {readinessResult.checks.map((check) => (
                <li
                  key={`${check.field}-${check.path}-${check.message}-${check.severity}`}
                  className="crosshook-onboarding-wizard__review-row"
                >
                  <span
                    aria-hidden="true"
                    style={{ color: resolveCheckColor(check.severity) }}
                    className="crosshook-onboarding-wizard__review-icon"
                  >
                    {resolveCheckIcon(check.severity)}
                  </span>
                  <span className="crosshook-onboarding-wizard__review-label">{check.message}</span>
                </li>
              ))}
            </ul>
            {(readinessResult.tool_checks?.length ?? 0) > 0 ? (
              <HostToolsReadinessSection
                toolChecks={readinessResult.tool_checks ?? []}
                detectedDistroFamily={readinessResult.detected_distro_family ?? ''}
                onDismissReadinessNag={onDismissReadinessNag}
              />
            ) : null}
          </>
        )}

        {umuInstallGuidance ? (
          <section
            className="crosshook-onboarding-wizard__umu-guidance"
            aria-label="UMU launcher install guidance"
            style={{ marginTop: 12 }}
          >
            <p className="crosshook-help-text" style={{ marginBottom: 8 }}>
              {umuInstallGuidance.description}
            </p>
            <div className="crosshook-onboarding-wizard__umu-guidance-actions">
              <button
                type="button"
                className="crosshook-button crosshook-button--secondary crosshook-button--sm"
                onClick={() => void handleCopyCommand()}
                aria-label={`Copy umu-launcher install command to clipboard`}
                title={umuInstallGuidance.install_command}
              >
                {copied ? 'Copied!' : 'Copy command'}
              </button>
              <button
                type="button"
                className="crosshook-button crosshook-button--secondary crosshook-button--sm"
                onClick={() => handleOpenDocs()}
                aria-label="Open umu-launcher install documentation in browser"
              >
                Open docs
              </button>
              {onDismissUmuInstallNag ? (
                <button
                  type="button"
                  className="crosshook-button crosshook-button--ghost crosshook-button--sm"
                  onClick={onDismissUmuInstallNag}
                  aria-label="Dismiss umu install reminder"
                >
                  Dismiss reminder
                </button>
              ) : null}
            </div>
            {copyFailed ? (
              <p className="crosshook-danger" role="alert">
                Failed to copy command.
              </p>
            ) : null}
          </section>
        ) : null}
      </section>

      {steamDeckCaveats != null ? (
        <section
          className="crosshook-onboarding-wizard__steam-deck-caveats"
          aria-label="Steam Deck gaming-mode caveats"
          style={{ marginTop: 12 }}
        >
          <p>{steamDeckCaveats.description}</p>
          <ul>
            {steamDeckCaveats.items.map((item, index) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: static content from backend
              <li key={index}>{item}</li>
            ))}
          </ul>
          <div className="crosshook-onboarding-wizard__steam-deck-caveats-actions">
            <button
              type="button"
              className="crosshook-button crosshook-button--secondary crosshook-button--sm"
              onClick={() => {
                void openUrl(steamDeckCaveats.docs_url).catch((err) => {
                  console.error('Failed to open Steam Deck caveats docs', err);
                });
              }}
              aria-label="Open Steam Deck gaming-mode caveats documentation in browser"
            >
              Open docs
            </button>
            {onDismissSteamDeckCaveats ? (
              <button
                type="button"
                className="crosshook-button crosshook-button--ghost crosshook-button--sm"
                onClick={onDismissSteamDeckCaveats}
                aria-label="Dismiss Steam Deck caveats"
              >
                Dismiss
              </button>
            ) : null}
          </div>
        </section>
      ) : null}

      <p className="crosshook-help-text" style={{ marginTop: 16 }}>
        Tip: Save now, or jump back to any step using <strong>Back</strong>.
      </p>
    </div>
  );
}

export default WizardReviewSummary;
