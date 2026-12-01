import { useEffect, useRef } from 'react';
import { claimStartupAction, fetchStartupReport, startRouteToOpen } from '@/lib/startupReport';
import type { StartRoute } from '@/types/startup';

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
        if (!active) return;
        const route = startRouteToOpen(report);
        if (route === null || !claimStartupAction('start_route')) return;
        onStartRouteRef.current(route);
      })
      .catch(() => {
        // Startup report unavailable — the Library stays open.
      });
    return () => {
      active = false;
    };
  }, []);
}
