import type { CachedHostReadinessSnapshot } from './onboarding-constants';

let cachedHostReadinessSnapshot: CachedHostReadinessSnapshot | null = null;

export function setCachedHostReadinessSnapshot(snapshot: CachedHostReadinessSnapshot | null): void {
  cachedHostReadinessSnapshot = snapshot;
}

export function getCachedHostReadinessSnapshot(): CachedHostReadinessSnapshot | null {
  return cachedHostReadinessSnapshot;
}

export function resetOnboardingState(): void {
  setCachedHostReadinessSnapshot(null);
}
