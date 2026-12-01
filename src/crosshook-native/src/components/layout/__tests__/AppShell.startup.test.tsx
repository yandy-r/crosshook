import { act, screen, waitFor, within } from '@testing-library/react';
import * as React from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { AppShell } from '@/components/layout/AppShell';
import { CollectionsProvider } from '@/context/CollectionsContext';
import { HostReadinessProvider } from '@/context/HostReadinessContext';
import { InspectorSelectionProvider } from '@/context/InspectorSelectionContext';
import { ProfileProvider } from '@/context/ProfileContext';
import { ProfileHealthProvider } from '@/context/ProfileHealthContext';
import { fetchStartupReport, resetStartupReportForTests, START_ROUTE_SESSION_KEY } from '@/lib/startupReport';
import { makeProfileDraft } from '@/test/fixtures';
import { renderWithMocks } from '@/test/render';
import { makeStartupReport } from '@/test/startupReportFixture';

vi.mock('@/lib/ipc', async () => {
  // Load inside the hoisted mock factory so the IPC mock is registered first.
  const { mockCallCommand } = await import('@/test/render');
  return { callCommand: mockCallCommand };
});

function AppShellInAppProviders() {
  return (
    <ProfileProvider>
      <ProfileHealthProvider>
        <HostReadinessProvider>
          <CollectionsProvider>
            <InspectorSelectionProvider>
              <AppShell controllerMode={false} />
            </InspectorSelectionProvider>
          </CollectionsProvider>
        </HostReadinessProvider>
      </ProfileHealthProvider>
    </ProfileProvider>
  );
}

describe('AppShell startup', () => {
  beforeEach(() => sessionStorage.removeItem(START_ROUTE_SESSION_KEY));

  it('opens onboarding once when the startup report shows it and there are no profiles', async () => {
    renderWithMocks(<AppShellInAppProviders />, {
      handlerOverrides: {
        get_startup_report: async () => makeStartupReport({ onboarding: { show: true, has_profiles: false } }),
      },
    });

    expect(await screen.findByRole('dialog')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Identity & Game' })).toBeInTheDocument();
    expect(screen.getAllByRole('dialog')).toHaveLength(1);
  });

  it('opens exactly one onboarding dialog and auto-loads once under StrictMode double mount', async () => {
    const profileLoad = vi.fn(async () =>
      makeProfileDraft({ game: { name: 'Test Game Alpha', executable_path: '/mock/game.exe' } })
    );
    renderWithMocks(
      <React.StrictMode>
        <AppShellInAppProviders />
      </React.StrictMode>,
      {
        handlerOverrides: {
          get_startup_report: async () =>
            makeStartupReport({
              auto_load_profile: 'Test Game Alpha',
              onboarding: { show: true, has_profiles: false },
            }),
          profile_load: profileLoad,
        },
      }
    );

    expect(await screen.findByRole('dialog')).toBeInTheDocument();
    await waitFor(() => expect(profileLoad).toHaveBeenCalledTimes(1));
    await act(async () => {
      await fetchStartupReport();
    });
    expect(screen.getAllByRole('dialog')).toHaveLength(1);
    expect(profileLoad).toHaveBeenCalledTimes(1);
  });

  it.each([
    ['overview', 'Overview'],
    ['launch-options', 'Launch options'],
    ['trainer', 'Trainer'],
    ['history', 'History'],
    ['compatibility', 'Compatibility'],
  ] as const)('opens the start route game at the %s tab', async (tab, label) => {
    renderWithMocks(
      <React.StrictMode>
        <AppShellInAppProviders />
      </React.StrictMode>,
      {
        handlerOverrides: {
          get_startup_report: async () => makeStartupReport({ start_route: { profile: 'Test Game Alpha', tab } }),
        },
      }
    );

    const detail = await screen.findByTestId('game-detail');
    expect(within(detail).getAllByText('Test Game Alpha').length).toBeGreaterThan(0);
    await waitFor(() =>
      expect(within(detail).getByRole('tab', { name: label })).toHaveAttribute('aria-selected', 'true')
    );
  });

  it('skips the auto-load for the route, and after a webview reload auto-loads on the Library', async () => {
    const AUTO = 'Dev Game Beta';
    const profileLoad = vi.fn(async (args: unknown) => {
      const { name } = args as { name: string };
      return makeProfileDraft({ game: { name, executable_path: '/mock/game.exe' } });
    });
    const loaded = () => profileLoad.mock.calls.map(([args]) => (args as { name: string }).name);
    const handlerOverrides = {
      get_startup_report: async () =>
        makeStartupReport({
          auto_load_profile: AUTO,
          start_route: { profile: 'Test Game Alpha', tab: 'history' },
        }),
      profile_load: profileLoad,
    };
    const { unmount } = renderWithMocks(<AppShellInAppProviders />, { handlerOverrides });
    await screen.findByTestId('game-detail');
    await waitFor(() => expect(loaded()).toContain('Test Game Alpha'));
    expect(loaded()).not.toContain(AUTO);
    unmount();
    resetStartupReportForTests();
    profileLoad.mockClear();

    renderWithMocks(<AppShellInAppProviders />, { handlerOverrides });
    await waitFor(() => expect(loaded()).toContain(AUTO));
    expect(loaded()).not.toContain('Test Game Alpha');
    expect(screen.queryByTestId('game-detail')).toBeNull();
  });

  it.each([
    ['no start route', async () => makeStartupReport()],
    [
      'a start route whose game is gone',
      async () => makeStartupReport({ start_route: { profile: 'Gone', tab: 'history' } }),
    ],
    [
      'no startup report',
      async () => {
        throw new Error('unavailable');
      },
    ],
  ])('stays on the Library with %s', async (_, report) => {
    renderWithMocks(<AppShellInAppProviders />, { handlerOverrides: { get_startup_report: report } });

    expect((await screen.findAllByText('Test Game Alpha')).length).toBeGreaterThan(0);
    await act(async () => {
      await fetchStartupReport().catch(() => undefined);
    });
    expect(screen.queryByTestId('game-detail')).toBeNull();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('does not open onboarding when the report has profiles', async () => {
    renderWithMocks(<AppShellInAppProviders />, {
      handlerOverrides: {
        get_startup_report: async () => makeStartupReport({ onboarding: { show: true, has_profiles: true } }),
      },
    });

    await act(async () => {
      await fetchStartupReport();
    });
    expect(screen.getByLabelText('CrossHook navigation')).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});
