import type { GameProfile } from '@/types/profile';

type PrefixDependencySource = {
  trainer?: Pick<GameProfile['trainer'], 'required_protontricks'>;
  local_override?: { trainer?: { extra_protontricks?: string[] } };
};

/**
 * Every prefix dependency the profile needs on this machine: the portable
 * `trainer.required_protontricks`, then the machine-local
 * `local_override.trainer.extra_protontricks`, without repeats. Mirrors
 * `GameProfile::prefix_dependencies` in crosshook-core.
 */
export function profilePrefixDependencies(profile: PrefixDependencySource): string[] {
  const portable = profile.trainer?.required_protontricks ?? [];
  const local = profile.local_override?.trainer?.extra_protontricks ?? [];
  return [...new Set([...portable, ...local])];
}
