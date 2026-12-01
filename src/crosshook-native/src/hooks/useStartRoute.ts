import { useEffect, useRef } from 'react';
import { claimStartupAction, fetchStartupReport } from '@/lib/startupReport';
import type { StartRoute } from '@/types/startup';

// sessionStorage: survives a webview reload (the process keeps its arguments), not a restart.
export const START_ROUTE_SESSION_KEY = 'crosshook.startRoute.opened';

function claimForSession(): boolean {
  try {
    if (sessionStorage.getItem(START_ROUTE_SESSION_KEY) === '1') return false;
    sessionStorage.setItem(START_ROUTE_SESSION_KEY, '1');
  } catch {
    // Storage unavailable — the per-page-load claim still applies.
  }
  return true;
}

/**
 * Opens the page Classic was started at (`--route`, "Switch to Classic at this tab"), once per
 * webview session. Without one, or when the report is unavailable, the shell stays on its Library.
 */
export function useStartRoute(onStartRoute: (route: StartRoute) => void): void {
  const onStartRouteRef = useRef(onStartRoute);
  onStartRouteRef.current = onStartRoute;

  useEffect(() => {
    let active = true;
    void fetchStartupReport()
      .then((report) => {
        if (!active || !report.start_route || !claimStartupAction('start_route')) return;
        if (!claimForSession()) return;
        onStartRouteRef.current(report.start_route);
      })
      .catch(() => {
        // Startup report unavailable — the Library stays open.
      });
    return () => {
      active = false;
    };
  }, []);
}
