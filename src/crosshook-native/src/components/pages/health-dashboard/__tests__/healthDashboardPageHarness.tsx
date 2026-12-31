/** Providers, fixtures and row readers shared by the tests that render the whole `HealthDashboardPage`. */
import { TooltipProvider } from '@radix-ui/react-tooltip';
import { act } from '@testing-library/react';
import type { ReactNode } from 'react';
import { CollectionsProvider } from '@/context/CollectionsContext';
import { HostReadinessProvider } from '@/context/HostReadinessContext';
import { PreferencesProvider } from '@/context/PreferencesContext';
import { ProfileProvider } from '@/context/ProfileContext';
import { ProfileHealthProvider } from '@/context/ProfileHealthContext';
import type { EnrichedProfileHealthReport } from '@/types/health';

export function healthReport(name: string): EnrichedProfileHealthReport {
  return {
    name,
    status: 'healthy',
    launch_method: 'proton_run',
    issues: [],
    checked_at: '2020-01-01T00:00:00.000Z',
    metadata: {
      profile_id: `pid-${name}`,
      last_success: null,
      failure_count_30d: 0,
      total_launches: 0,
      launcher_drift_state: null,
      is_community_import: false,
      is_favorite: false,
    },
  };
}

export function HealthDashboardProviders({ children }: { children: ReactNode }) {
  return (
    <TooltipProvider>
      <ProfileProvider>
        <PreferencesProvider>
          <ProfileHealthProvider>
            <HostReadinessProvider>
              <CollectionsProvider>{children}</CollectionsProvider>
            </HostReadinessProvider>
          </ProfileHealthProvider>
        </PreferencesProvider>
      </ProfileProvider>
    </TooltipProvider>
  );
}

export function rowNames(): string[] {
  return Array.from(document.querySelectorAll('tr.crosshook-health-dashboard-row td:nth-child(2)')).map(
    (cell) => cell.textContent ?? ''
  );
}

/** Crosses several macrotask boundaries so every queued refresh settles. */
export async function settle(): Promise<void> {
  for (let i = 0; i < 5; i += 1) {
    const { promise, resolve } = Promise.withResolvers<void>();
    setTimeout(resolve, 0);
    await act(async () => {
      await promise;
    });
  }
}
