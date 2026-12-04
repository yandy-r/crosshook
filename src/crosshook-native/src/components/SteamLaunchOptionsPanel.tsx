import { useEffect, useId, useMemo, useState } from 'react';
import { formatInvokeError } from '@/hooks/profile/formatInvokeError';
import { callCommand } from '@/lib/ipc';
import { useCapabilityGate } from '../hooks/useCapabilityGate';
import type { LaunchCommandArguments } from '../types/launch-command-arguments';
import { DEFAULT_LAUNCH_COMMAND_ARGUMENTS } from '../types/launch-command-arguments';
import type { LaunchOptimizationId } from '../types/launch-optimizations';
import type { GamescopeConfig } from '../types/profile';
import { copyToClipboard } from '../utils/clipboard';

interface SteamLaunchOptionsPanelProps {
  enabledOptionIds: readonly LaunchOptimizationId[];
  /** Profile `launch.custom_env_vars` — merged into the Steam launch options prefix after optimizations. */
  customEnvVars?: Readonly<Record<string, string>>;
  /** Profile `launch.command_arguments` — appended after `%command%` in the generated line. */
  commandArguments?: LaunchCommandArguments;
  /** When provided and enabled, gamescope wrapping is included in the generated command. */
  gamescopeConfig?: GamescopeConfig;
  className?: string;
}

function useSteamLaunchOptions({
  enabledOptionIds,
  customEnvVars,
  commandArguments = DEFAULT_LAUNCH_COMMAND_ARGUMENTS,
  gamescopeConfig,
}: SteamLaunchOptionsPanelProps) {
  const request = useMemo(
    () => ({
      enabledOptionIds,
      customEnvVars: customEnvVars ?? {},
      gamescope: gamescopeConfig ?? null,
      enabledArgumentIds: commandArguments.enabled_argument_ids,
      customCommandArgs: commandArguments.custom_args,
    }),
    [enabledOptionIds, customEnvVars, gamescopeConfig, commandArguments]
  );
  const [result, setResult] = useState<{
    request: typeof request;
    command?: string;
    error?: string;
  }>();

  useEffect(() => {
    let cancelled = false;
    void callCommand<string>('build_steam_launch_options_command', request).then(
      (command) => {
        if (!cancelled) setResult({ request, command });
      },
      (err: unknown) => {
        if (!cancelled) setResult({ request, error: formatInvokeError(err) });
      }
    );
    return () => {
      cancelled = true;
    };
  }, [request]);

  return result?.request === request ? result : undefined;
}

export function SteamLaunchOptionsPanel(props: SteamLaunchOptionsPanelProps) {
  const { enabledOptionIds, gamescopeConfig, className } = props;
  const titleId = useId();
  const result = useSteamLaunchOptions(props);
  const { command, error } = result ?? {};
  const loading = !result;
  const [copyFeedback, setCopyFeedback] = useState<{ result: typeof result; label: string }>();
  const gamescopeGate = useCapabilityGate('gamescope');
  const mangohudGate = useCapabilityGate('mangohud');
  const gamemodeGate = useCapabilityGate('gamemode');

  useEffect(() => {
    if (!copyFeedback) return;
    const timeout = window.setTimeout(() => setCopyFeedback(undefined), 2000);
    return () => window.clearTimeout(timeout);
  }, [copyFeedback]);

  async function handleCopy(line: string) {
    try {
      await copyToClipboard(line);
      setCopyFeedback({ result, label: 'Copied' });
    } catch {
      setCopyFeedback({ result, label: 'Copy failed' });
    }
  }

  const rootClass = ['crosshook-panel', 'crosshook-steam-launch-options', className].filter(Boolean).join(' ');
  const advisoryLines = [
    gamescopeConfig?.enabled && gamescopeGate.state === 'unavailable' ? gamescopeGate.rationale : null,
    enabledOptionIds.includes('show_mangohud_overlay') && mangohudGate.state === 'unavailable'
      ? mangohudGate.rationale
      : null,
    enabledOptionIds.includes('use_gamemode') && gamemodeGate.state === 'unavailable' ? gamemodeGate.rationale : null,
  ].filter((value): value is string => Boolean(value));

  return (
    <section className={rootClass} aria-labelledby={titleId}>
      <div className="crosshook-steam-launch-options__header">
        <h2 id={titleId} className="crosshook-steam-launch-options__title">
          Steam launch options
        </h2>
        <ol className="crosshook-help-text crosshook-steam-launch-options__steps">
          <li>Open Steam and find the game in your Library.</li>
          <li>
            Open the game’s <strong>Properties</strong>.
          </li>
          <li>
            Select <strong>General</strong>.
          </li>
          <li>
            Paste the line into <strong>Launch Options</strong>.
          </li>
        </ol>
      </div>

      {advisoryLines.length > 0 ? (
        <div className="crosshook-warning-banner" role="note">
          {advisoryLines.join(' ')}
        </div>
      ) : null}

      {error ? (
        <div className="crosshook-error-banner crosshook-error-banner--section" role="alert">
          {error}
        </div>
      ) : null}

      <div className="crosshook-steam-launch-options__row">
        <pre className="crosshook-steam-launch-options__preview crosshook-console__code" aria-busy={loading}>
          {loading ? 'Generating…' : (command ?? '—')}
        </pre>
        {command?.trim() ? (
          <button
            type="button"
            className="crosshook-button crosshook-button--secondary"
            onClick={() => void handleCopy(command)}
          >
            {copyFeedback && copyFeedback.result === result ? copyFeedback.label : 'Copy'}
          </button>
        ) : null}
      </div>
    </section>
  );
}

export default SteamLaunchOptionsPanel;
