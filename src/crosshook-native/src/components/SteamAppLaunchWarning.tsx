import type { LaunchMethod } from '@/types/profile';

export function SteamAppLaunchWarning({ method, steamAppId }: { method: LaunchMethod; steamAppId?: string }) {
  if (method !== 'proton_run' || !steamAppId?.trim()) return null;

  return (
    <div className="crosshook-warning-banner" role="note">
      This profile has a Steam App ID. Use Steam App Launch (<code>steam_applaunch</code>) so Steam starts the game.
    </div>
  );
}
