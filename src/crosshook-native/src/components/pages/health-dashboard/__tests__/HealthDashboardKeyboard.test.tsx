import { act, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { type ReactNode, useEffect } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useGamepadNav } from '@/hooks/useGamepadNav';
import { makeProfileDraft } from '@/test/fixtures';
import { renderWithMocks } from '@/test/render';
import { makeStartupReport } from '@/test/startupReportFixture';
import type { EnrichedHealthSummary } from '@/types/health';
import type { AppNavigateOptions } from '@/types/navigation';
import { HealthDashboardPage } from '../../HealthDashboardPage';
import { HealthDashboardProviders, healthReport, rowNames, settle } from './healthDashboardPageHarness';

// `vi.mock` factories are hoisted above static imports, so the shared mock
// bridge must be loaded inside the factory.
vi.mock('@/lib/ipc', async () => {
  const { mockCallCommand } = await import('@/test/render');
  return { callCommand: mockCallCommand };
});

const summary: EnrichedHealthSummary = {
  profiles: [{ ...healthReport('Alpha'), status: 'broken' }, healthReport('Beta'), healthReport('Gamma')],
  healthy_count: 2,
  stale_count: 0,
  broken_count: 1,
  total_count: 3,
  validated_at: '2020-01-01T00:00:00.000Z',
};

/** The app shell's keyboard navigation, which turns Enter into a click on the focused element. */
function ShellNavigation({ children }: { children: ReactNode }) {
  const { rootRef } = useGamepadNav({ enabled: false });
  useEffect(() => {
    rootRef.current = document.body;
  }, [rootRef]);
  return children;
}

function PlainPage({ children }: { children: ReactNode }) {
  return children;
}

describe.each([
  ['without the shell navigation', PlainPage],
  ['with the shell navigation', ShellNavigation],
])('HealthDashboardPage keyboard use %s', (_name, Shell) => {
  let onNavigate: ReturnType<typeof vi.fn<(route: string, options?: AppNavigateOptions) => void>>;

  beforeEach(async () => {
    vi.spyOn(console, 'debug').mockImplementation(() => {});
    onNavigate = vi.fn();
    const report = makeStartupReport();
    renderWithMocks(
      <HealthDashboardProviders>
        <Shell>
          <HealthDashboardPage onNavigate={onNavigate} />
        </Shell>
      </HealthDashboardProviders>,
      {
        handlerOverrides: {
          profile_list: async () => ['Alpha', 'Beta', 'Gamma'],
          profile_list_favorites: async () => ['Beta'],
          profile_load: async () => makeProfileDraft(),
          get_cached_health_snapshots: async () => [],
          get_cached_offline_readiness_snapshots: async () => [],
          get_startup_report: async () => ({
            ...report,
            jobs: { ...report.jobs, health: { state: 'complete' as const, data: summary } },
          }),
          batch_validate_profiles: async () => summary,
        },
      }
    );
    await waitFor(() => expect(rowNames()).toHaveLength(3));
    await settle();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  function row(name: RegExp): HTMLElement {
    return screen.getByRole('row', { name });
  }

  it('opens the profile without toggling the row when Enter is pressed on Fix', async () => {
    const user = userEvent.setup();
    act(() => screen.getByRole('button', { name: 'Fix Alpha' }).focus());

    await user.keyboard('{Enter}');
    await settle();

    expect(row(/^Alpha/)).toHaveAttribute('aria-expanded', 'false');
    expect(onNavigate).toHaveBeenCalledTimes(1);
  });

  it('expands and collapses the focused row with Enter', async () => {
    const user = userEvent.setup();
    act(() => row(/^Beta/).focus());

    await user.keyboard('{Enter}');
    expect(row(/^Beta/)).toHaveAttribute('aria-expanded', 'true');

    await user.keyboard('{Enter}');
    expect(row(/^Beta/)).toHaveAttribute('aria-expanded', 'false');
  });

  it('sorts from a focused header button', async () => {
    const user = userEvent.setup();
    const header = screen.getByRole('columnheader', { name: 'Issues' });
    const button = screen.getByRole('button', { name: 'Issues' });
    expect(header).toHaveAttribute('aria-sort', 'none');
    expect(button.tabIndex).toBe(0);
    act(() => button.focus());

    await user.keyboard('{Enter}');
    expect(header).toHaveAttribute('aria-sort', 'ascending');

    await user.keyboard(' ');
    expect(header).toHaveAttribute('aria-sort', 'descending');
    expect(button).toHaveFocus();
  });

  it('sorts by favorite in both directions', async () => {
    const user = userEvent.setup();
    const button = screen.getByRole('button', { name: 'Favorite' });

    await user.click(button);
    expect(rowNames()).toEqual(['Alpha', 'Gamma', 'Beta']);

    await user.click(button);
    expect(rowNames()).toEqual(['Beta', 'Gamma', 'Alpha']);

    // Any other sort pins favorites to the top again.
    await user.click(screen.getByRole('button', { name: 'Name' }));
    expect(rowNames()).toEqual(['Beta', 'Alpha', 'Gamma']);
  });
});
