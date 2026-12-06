import type { LaunchSettingsEntry } from './launch-settings';
import './launch-settings-review.css';

export const LAUNCH_SETTINGS_REVIEW_TITLE = 'Review launch settings';
export const LAUNCH_SETTINGS_REVIEW_DESCRIPTION =
  'These settings can affect how CrossHook launches the game or trainer. Confirm only if you trust the source and want to save these settings.';

export function LaunchSettingsReview({ entries }: { entries: LaunchSettingsEntry[] }) {
  return (
    <dl className="crosshook-launch-settings-review">
      {entries.map(({ label, value }) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd>
            <code>{value}</code>
          </dd>
        </div>
      ))}
    </dl>
  );
}
