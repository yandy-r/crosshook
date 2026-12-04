import type { GameProfile } from '@/types/profile';
import { resolveArtAppId } from '@/utils/art';
import { configuredLaunchMethod } from '@/utils/launch';
import { SteamAppLaunchWarning } from './SteamAppLaunchWarning';
import { SteamLaunchOptionsPanel } from './SteamLaunchOptionsPanel';

/** Read-only Steam launch guidance for a profile draft or a loaded profile. */
export function SteamProfileLaunchGuidance({ profile }: { profile: GameProfile }) {
  const { launch } = profile;
  const method = configuredLaunchMethod(launch.method);
  if (method === 'steam_applaunch') {
    return (
      <SteamLaunchOptionsPanel
        enabledOptionIds={launch.optimizations.enabled_option_ids}
        customEnvVars={launch.custom_env_vars}
        commandArguments={launch.command_arguments}
        gamescopeConfig={launch.gamescope}
      />
    );
  }
  return method ? <SteamAppLaunchWarning method={method} steamAppId={resolveArtAppId(profile)} /> : null;
}
