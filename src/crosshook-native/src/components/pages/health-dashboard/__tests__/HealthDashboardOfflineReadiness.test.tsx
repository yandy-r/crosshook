import { act, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, type Mock, vi } from 'vitest';
import { renderWithMocks } from '@/test/render';
import { makeStartupReport } from '@/test/startupReportFixture';
import type { EnrichedHealthSummary } from '@/types/health';
import type { OfflineReadinessReport } from '@/types/offline';
import { HealthDashboardPage } from '../../HealthDashboardPage';
import { HealthDashboardProviders, healthReport, rowNames, settle } from './healthDashboardPageHarness';

// `vi.mock` factories are hoisted above static imports, so the shared mock
// bridge must be loaded inside the factory.
vi.mock('@/lib/ipc', async () => {
  const { mockCallCommand } = await import('@/test/render');
  return { callCommand: mockCallCommand };
});

const summary: EnrichedHealthSummary = {
  profiles: [healthReport('Alpha'), healthReport('Beta')],
  healthy_count: 2,
  stale_count: 0,
  broken_count: 0,
  total_count: 2,
  validated_at: '2020-01-01T00:00:00.000Z',
};

function offlineReport(name: string, score: number): OfflineReadinessReport {
  return {
    profile_name: name,
    score,
    readiness_state: 'ready',
    trainer_type: 'unknown',
    checks: [],
    blocking_reasons: [],
    checked_at: '2020-01-01T00:00:00.000Z',
  };
}

function rowOfflineScores(): number[] {
  return Array.from(
    document.querySelectorAll('tr.crosshook-health-dashboard-row .crosshook-offline-badge > .crosshook-muted')
  ).map((score) => Number(score.textContent));
}

function renderDashboard(batchOfflineReadiness: () => Promise<OfflineReadinessReport[]>): void {
  const report = makeStartupReport();
  renderWithMocks(
    <HealthDashboardProviders>
      <HealthDashboardPage />
    </HealthDashboardProviders>,
    {
      handlerOverrides: {
        profile_list: async () => ['Alpha', 'Beta'],
        profile_list_favorites: async () => [],
        get_cached_health_snapshots: async () => [],
        get_cached_offline_readiness_snapshots: async () => [],
        get_startup_report: async () => ({
          ...report,
          jobs: {
            ...report.jobs,
            health: { state: 'complete' as const, data: summary },
            offline_readiness: { state: 'complete' as const, data: { total_profiles: 2 } },
          },
        }),
        batch_validate_profiles: async () => summary,
        batch_offline_readiness: batchOfflineReadiness,
      },
    }
  );
}

describe('HealthDashboardPage offline readiness', () => {
  let batchOfflineReadiness: Mock<() => Promise<OfflineReadinessReport[]>>;

  beforeEach(async () => {
    vi.spyOn(console, 'debug').mockImplementation(() => {});
    // A second batch run would return the opposite scores, so a sort that reads
    // another run than the column does shows up as a wrong order.
    batchOfflineReadiness = vi
      .fn(async () => [offlineReport('Alpha', 10), offlineReport('Beta', 90)])
      .mockImplementationOnce(async () => [offlineReport('Alpha', 90), offlineReport('Beta', 10)]);
    renderDashboard(batchOfflineReadiness);
    await waitFor(() => expect(rowOfflineScores()).toHaveLength(2));
    await settle();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('runs one offline readiness batch when the page opens', () => {
    expect(batchOfflineReadiness).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('sorts the offline column by the scores it shows', async () => {
    const offlineHeader = screen.getByText('Offline', { selector: 'th *' });

    await act(async () => offlineHeader.click());
    expect(rowOfflineScores()).toEqual([10, 90]);
    expect(rowNames()).toEqual(['Beta', 'Alpha']);

    await act(async () => offlineHeader.click());
    expect(rowOfflineScores()).toEqual([90, 10]);
    expect(rowNames()).toEqual(['Alpha', 'Beta']);
  });
});

describe('HealthDashboardPage offline readiness failure', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('shows an error when the batch fails', async () => {
    vi.spyOn(console, 'debug').mockImplementation(() => {});
    renderDashboard(async () => {
      throw new Error('metadata store unavailable');
    });

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('Offline readiness check failed.');
    expect(alert).toHaveTextContent('metadata store unavailable');
    await waitFor(() => expect(rowNames()).toHaveLength(2));
  });
});
