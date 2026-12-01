import type { StartRoute, StartupReport } from '../types/startup';
import { callCommand } from './ipc';
import { type StartupAction, startupReportState } from './startupReportState';

export { resetStartupReportForTests, type StartupAction } from './startupReportState';

/**
 * Memoized pull for once-per-page-load actions. Job consumers request a fresh
 * snapshot after registering listeners. A rejected memoized fetch can retry.
 */
export function fetchStartupReport(options?: { fresh?: boolean }): Promise<StartupReport> {
  if (options?.fresh) {
    return callCommand<StartupReport>('get_startup_report');
  }
  if (startupReportState.memoized === null) {
    const request = callCommand<StartupReport>('get_startup_report').catch((error: unknown) => {
      if (startupReportState.memoized === request) {
        startupReportState.memoized = null;
      }
      throw error;
    });
    startupReportState.memoized = request;
  }
  return startupReportState.memoized;
}

// sessionStorage: survives a webview reload (the process keeps its arguments), not a restart.
export const START_ROUTE_SESSION_KEY = 'crosshook.startRoute.opened';

function claimStartRouteForSession(): boolean {
  try {
    if (sessionStorage.getItem(START_ROUTE_SESSION_KEY) === '1') return false;
    sessionStorage.setItem(START_ROUTE_SESSION_KEY, '1');
  } catch {
    // Storage unavailable: a reload reopens the route.
  }
  return true;
}

/**
 * The start route this page load opens, or null (none, or already opened before a reload).
 * Decided once per page load, so the auto-load and the shell agree whichever asks first.
 */
export function startRouteToOpen(report: StartupReport): StartRoute | null {
  if (startupReportState.startRoute === undefined) {
    const route = report.start_route;
    startupReportState.startRoute = route && claimStartRouteForSession() ? route : null;
  }
  return startupReportState.startRoute;
}

/** Returns true exactly once per page load for each startup action. */
export function claimStartupAction(action: StartupAction): boolean {
  if (startupReportState.claimed.has(action)) {
    return false;
  }
  startupReportState.claimed.add(action);
  return true;
}
