// Module state for `startupReport.ts`, kept in its own ipc-free module so the mock
// environment reset (and the Vitest setup) can clear it without importing `./ipc`
// before a test's `vi.mock('@/lib/ipc')` registration.
import type { StartRoute, StartupReport } from '../types/startup';

export type StartupAction = 'auto_load_profile' | 'onboarding_prompt' | 'start_route' | 'flatpak_migration_notice';

export const startupReportState: {
  memoized: Promise<StartupReport> | null;
  claimed: Set<StartupAction>;
  /** This page load's `startRouteToOpen` decision; `undefined` until made. */
  startRoute: StartRoute | null | undefined;
} = {
  memoized: null,
  claimed: new Set<StartupAction>(),
  startRoute: undefined,
};

export function resetStartupReportForTests(): void {
  startupReportState.memoized = null;
  startupReportState.claimed.clear();
  startupReportState.startRoute = undefined;
}
