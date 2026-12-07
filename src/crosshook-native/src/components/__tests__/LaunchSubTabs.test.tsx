import { TooltipProvider } from '@radix-ui/react-tooltip';
import { act, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { type ReactNode, useEffect, useRef } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { LaunchSubTabsProps } from '@/components/LaunchSubTabs';
import { LaunchSubTabs } from '@/components/LaunchSubTabs';
import { CollectionsProvider } from '@/context/CollectionsContext';
import { HostReadinessProvider } from '@/context/HostReadinessContext';
import { LaunchStateProvider, useLaunchStateContext } from '@/context/LaunchStateContext';
import { PreferencesProvider } from '@/context/PreferencesContext';
import { ProfileProvider, useProfileContext } from '@/context/ProfileContext';
import { ProfileHealthProvider } from '@/context/ProfileHealthContext';
import { makeCommandArgumentCatalogPayload, makeProfileDraft } from '@/test/fixtures';
import { renderWithMocks } from '@/test/render';
import type { LaunchAutoSaveStatus, LaunchMethod } from '@/types';
import { DEFAULT_LAUNCH_COMMAND_ARGUMENTS } from '@/types/launch-command-arguments';
import { DEFAULT_GAMESCOPE_CONFIG, DEFAULT_MANGOHUD_CONFIG } from '@/types/profile';

vi.mock('@/lib/ipc', async () => {
  const { mockCallCommand } = await import('@/test/render');
  return { callCommand: mockCallCommand };
});

// Minimal props for LaunchSubTabs - only required fields
function makeSubTabsProps(overrides: Partial<LaunchSubTabsProps> = {}): LaunchSubTabsProps {
  return {
    launchMethod: 'proton_run',
    steamAppId: undefined,
    gamescopeConfig: DEFAULT_GAMESCOPE_CONFIG,
    onGamescopeChange: vi.fn(),
    isInsideGamescopeSession: false,
    mangoHudConfig: DEFAULT_MANGOHUD_CONFIG,
    onMangoHudChange: vi.fn(),
    showMangoHudOverlayEnabled: false,
    enabledOptionIds: [],
    onToggleOption: vi.fn(),
    launchOptimizationsStatus: { tone: 'idle', label: '' },
    catalog: null,
    commandArguments: DEFAULT_LAUNCH_COMMAND_ARGUMENTS,
    onToggleCommandArgument: vi.fn(),
    onUpdateCommandArgumentsCustomArgs: vi.fn(),
    commandArgumentCatalog: makeCommandArgumentCatalogPayload(),
    profileName: 'test-profile',
    onUpdateProfile: vi.fn(),
    showProtonDbLookup: false,
    onApplyProtonDbEnvVars: vi.fn(),
    applyingProtonDbGroupId: null,
    protonDbStatusMessage: null,
    pendingProtonDbOverwrite: null,
    onConfirmProtonDbOverwrite: vi.fn(),
    onCancelProtonDbOverwrite: vi.fn(),
    onUpdateProtonDbResolution: vi.fn(),
    gamescopeAutoSaveStatus: { tone: 'idle', label: '' },
    mangoHudAutoSaveStatus: { tone: 'idle', label: '' },
    ...overrides,
  };
}

const baseHandlerOverrides = {
  collection_list: async () => [],
  collection_list_profiles: async () => [],
  validate_launch: async () => null,
  check_offline_readiness: async () => ({
    profile_name: 'test-profile',
    score: 100,
    readiness_state: 'ready',
    trainer_type: 'dll',
    checks: [],
    blocking_reasons: [],
    checked_at: '2026-04-23T12:00:00.000Z',
  }),
  list_running_sessions: async () => ({ sessions: [], seq: 0 }),
  check_gamescope_session: async () => false,
  get_optimization_catalog: async () => null,
  get_command_argument_catalog: async () => makeCommandArgumentCatalogPayload(),
  get_trainer_type_catalog: async () => [],
  get_cached_health_snapshots: async () => [],
  get_cached_offline_readiness_snapshots: async () => [],
  batch_offline_readiness: async () => [],
  get_capabilities: async () => [],
  check_generalized_readiness: async () => ({
    checks: [],
    all_passed: true,
    critical_failures: 0,
    warnings: 0,
    umu_install_guidance: null,
    steam_deck_caveats: null,
    tool_checks: [],
    detected_distro_family: null,
  }),
  get_cached_host_readiness_snapshot: async () => null,
  protondb_fetch_recommendations: async () => null,
};

function SubTabsTestProviders({ children }: { children: ReactNode }) {
  return (
    <TooltipProvider>
      <ProfileProvider>
        <PreferencesProvider>
          <ProfileHealthProvider>
            <HostReadinessProvider>
              <CollectionsProvider>
                <LaunchStateProvider>{children}</LaunchStateProvider>
              </CollectionsProvider>
            </HostReadinessProvider>
          </ProfileHealthProvider>
        </PreferencesProvider>
      </ProfileProvider>
    </TooltipProvider>
  );
}

function LaunchSubTabsSeed({ launchWarningsTrigger = 0 }: { launchWarningsTrigger?: number }) {
  const { selectProfile, updateProfile } = useProfileContext();
  const { launchGame } = useLaunchStateContext();
  const handledTriggerRef = useRef(0);
  const seededRef = useRef(false);

  useEffect(() => {
    if (seededRef.current) {
      return;
    }
    seededRef.current = true;
    updateProfile(() =>
      makeProfileDraft({
        game: { name: 'test-profile', executable_path: '/mock/game.exe' },
        trainer: {
          path: '/mock/trainer.exe',
          type: 'dll',
          loading_mode: 'source_directory',
        },
        runtime: { prefix_path: '/mock/pfx', proton_path: '/mock/proton', working_directory: '' },
      })
    );
    void selectProfile('test-profile');
  }, [selectProfile, updateProfile]);

  useEffect(() => {
    if (launchWarningsTrigger === 0 || handledTriggerRef.current === launchWarningsTrigger) {
      return;
    }
    handledTriggerRef.current = launchWarningsTrigger;
    void launchGame();
  }, [launchGame, launchWarningsTrigger]);

  return null;
}

function renderSubTabs(
  props: LaunchSubTabsProps,
  options: Parameters<typeof renderWithMocks>[1] = {},
  seed: {
    launchWarningsTrigger?: number;
  } = {}
) {
  return renderWithMocks(
    <SubTabsTestProviders>
      <LaunchSubTabsSeed {...seed} />
      <LaunchSubTabs {...props} />
    </SubTabsTestProviders>,
    options
  );
}

describe('LaunchSubTabs', () => {
  let consoleErrorSpy: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    consoleErrorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    vi.spyOn(console, 'debug').mockImplementation(() => {});
    vi.spyOn(console, 'warn').mockImplementation(() => {});
  });

  afterEach(() => {
    vi.restoreAllMocks();
    vi.useRealTimers();
  });

  it('(a) combined autosave chip uses TONE_PRIORITY — error wins over success and saving', async () => {
    // gamescope=success (priority 1), mangohud=error (priority 4), optimizations=saving (priority 3)
    // Result tone should be 'error' (highest priority = 4)
    const gamescopeStatus: LaunchAutoSaveStatus = { tone: 'success', label: 'Gamescope saved' };
    const mangohudStatus: LaunchAutoSaveStatus = { tone: 'error', label: 'MangoHud error' };
    const optimizationsStatus = { tone: 'saving' as const, label: 'Saving...' };
    const commandArgumentsStatus: LaunchAutoSaveStatus = { tone: 'success', label: 'Arguments saved' };

    const { container } = renderSubTabs(
      makeSubTabsProps({
        launchMethod: 'proton_run',
        gamescopeAutoSaveStatus: gamescopeStatus,
        mangoHudAutoSaveStatus: mangohudStatus,
        launchOptimizationsStatus: optimizationsStatus,
        commandArgumentsAutoSaveStatus: commandArgumentsStatus,
      }),
      { handlerOverrides: baseHandlerOverrides }
    );

    // The chip's visibility is driven by useEffect; no timer for 'error' tone.
    // Wait for the DOM to reflect the combined status.
    await waitFor(() => {
      const chip = container.querySelector('.crosshook-launch-autosave-chip--error');
      expect(chip).toBeInTheDocument();
    });

    expect(consoleErrorSpy).not.toHaveBeenCalled();
  });

  it('shows the Command Arguments tab for proton_run', async () => {
    renderSubTabs(makeSubTabsProps({ launchMethod: 'proton_run' }), {
      handlerOverrides: baseHandlerOverrides,
    });

    await waitFor(() => {
      expect(screen.getByRole('tab', { name: 'Command Arguments' })).toBeInTheDocument();
    });

    expect(consoleErrorSpy).not.toHaveBeenCalled();
  });

  it('shows Command Arguments panel content when the Command Arguments tab is active', async () => {
    const user = userEvent.setup({ delay: null });

    await act(async () => {
      renderSubTabs(makeSubTabsProps({ launchMethod: 'proton_run' }), { handlerOverrides: baseHandlerOverrides });
    });

    const tab = screen.getByRole('tab', { name: 'Command Arguments', selected: false });
    await act(async () => {
      await user.click(tab);
    });

    expect(tab).toHaveAttribute('aria-selected', 'true');
    const panel = screen.getByRole('tabpanel', { name: 'Command Arguments' });
    expect(within(panel).getByRole('heading', { name: 'Command Arguments' })).toBeVisible();
    expect(consoleErrorSpy).not.toHaveBeenCalled();
  });

  it('shows the Command Arguments tab for steam_applaunch', async () => {
    renderSubTabs(makeSubTabsProps({ launchMethod: 'steam_applaunch' }), {
      handlerOverrides: baseHandlerOverrides,
    });

    await waitFor(() => {
      expect(screen.getByRole('tab', { name: 'Command Arguments' })).toBeInTheDocument();
    });

    expect(consoleErrorSpy).not.toHaveBeenCalled();
  });

  it('shows where to paste the exact Steam line and copies it verbatim', async () => {
    const user = userEvent.setup();
    const line = 'SteamDeck=1 %command% "--name=two words"';
    renderSubTabs(makeSubTabsProps({ launchMethod: 'steam_applaunch' }), {
      handlerOverrides: {
        ...baseHandlerOverrides,
        build_steam_launch_options_command: async () => line,
      },
    });

    await user.click(screen.getByRole('tab', { name: 'Steam Options' }));
    const panel = screen.getByRole('region', { name: 'Steam launch options', exact: true });
    expect(
      within(panel)
        .getAllByRole('listitem')
        .map((step) => step.textContent)
    ).toEqual([
      'Open Steam and find the game in your Library.',
      'Open the game’s Properties.',
      'Select General.',
      'Paste the line into Launch Options.',
    ]);
    expect(await within(panel).findByText(line)).toBeInTheDocument();
    await user.click(within(panel).getByRole('button', { name: 'Copy' }));
    expect(await navigator.clipboard.readText()).toBe(line);
    expect(within(panel).getByRole('button', { name: 'Copied' })).toBeInTheDocument();
  });

  it('shows the builder error without a Copy action', async () => {
    const user = userEvent.setup();
    renderSubTabs(makeSubTabsProps({ launchMethod: 'steam_applaunch' }), {
      handlerOverrides: {
        ...baseHandlerOverrides,
        build_steam_launch_options_command: async () => {
          throw new Error('Invalid environment variable name');
        },
      },
    });

    await user.click(screen.getByRole('tab', { name: 'Steam Options' }));
    const panel = screen.getByRole('region', { name: 'Steam launch options', exact: true });
    expect(await within(panel).findByRole('alert')).toHaveTextContent('Invalid environment variable name');
    expect(within(panel).queryByRole('button', { name: 'Copy' })).not.toBeInTheDocument();
  });

  it('recommends Steam App Launch for direct Proton with a Steam App ID', () => {
    renderSubTabs(makeSubTabsProps({ launchMethod: 'proton_run', steamAppId: '12345' }), {
      handlerOverrides: baseHandlerOverrides,
    });

    expect(screen.getByText(/Use Steam App Launch/)).toHaveTextContent('steam_applaunch');
  });

  it('threads command arguments into the Steam launch options preview', async () => {
    const user = userEvent.setup();

    renderSubTabs(
      makeSubTabsProps({
        launchMethod: 'steam_applaunch',
        commandArguments: {
          enabled_argument_ids: ['force_vulkan'],
          custom_args: ['--extra'],
        },
      }),
      { handlerOverrides: baseHandlerOverrides }
    );

    await user.click(screen.getByRole('tab', { name: 'Steam Options' }));

    await waitFor(() => {
      const preview = document.querySelector('.crosshook-steam-launch-options__preview');
      expect(preview).toHaveTextContent('%command% -force-vulkan --extra');
    });

    expect(consoleErrorSpy).not.toHaveBeenCalled();
  });

  it('(b) tab visibility matrix — native only shows environment and offline tabs', async () => {
    const user = userEvent.setup();

    renderSubTabs(makeSubTabsProps({ launchMethod: 'native' }), {
      handlerOverrides: baseHandlerOverrides,
    });

    await waitFor(() => {
      expect(screen.getByRole('tab', { name: 'Environment' })).toBeInTheDocument();
      expect(screen.getByRole('tab', { name: 'Offline' })).toBeInTheDocument();
    });

    // native: no gamescope, mangohud, optimizations, command arguments, steam-options
    expect(screen.queryByRole('tab', { name: 'Gamescope' })).not.toBeInTheDocument();
    expect(screen.queryByRole('tab', { name: 'MangoHud' })).not.toBeInTheDocument();
    expect(screen.queryByRole('tab', { name: 'Optimizations' })).not.toBeInTheDocument();
    expect(screen.queryByRole('tab', { name: 'Command Arguments' })).not.toBeInTheDocument();
    expect(screen.queryByRole('tab', { name: 'Steam Options' })).not.toBeInTheDocument();

    // Suppress unused warning
    void user;

    expect(consoleErrorSpy).not.toHaveBeenCalled();
  });

  it('(b) tab visibility matrix — proton_run shows gamescope, mangohud, optimizations, command arguments; not steam-options', async () => {
    renderSubTabs(makeSubTabsProps({ launchMethod: 'proton_run' }), {
      handlerOverrides: baseHandlerOverrides,
    });

    await waitFor(() => {
      expect(screen.getByRole('tab', { name: 'Gamescope' })).toBeInTheDocument();
      expect(screen.getByRole('tab', { name: 'MangoHud' })).toBeInTheDocument();
      expect(screen.getByRole('tab', { name: 'Optimizations' })).toBeInTheDocument();
      expect(screen.getByRole('tab', { name: 'Command Arguments' })).toBeInTheDocument();
      expect(screen.getByRole('tab', { name: 'Environment' })).toBeInTheDocument();
      expect(screen.getByRole('tab', { name: 'Offline' })).toBeInTheDocument();
    });

    expect(screen.queryByRole('tab', { name: 'Steam Options' })).not.toBeInTheDocument();

    expect(consoleErrorSpy).not.toHaveBeenCalled();
  });

  it('(b) tab visibility matrix — steam_applaunch shows steam-options, gamescope, mangohud, optimizations, command arguments', async () => {
    renderSubTabs(makeSubTabsProps({ launchMethod: 'steam_applaunch' }), {
      handlerOverrides: baseHandlerOverrides,
    });

    await waitFor(() => {
      expect(screen.getByRole('tab', { name: 'Steam Options' })).toBeInTheDocument();
      expect(screen.getByRole('tab', { name: 'Gamescope' })).toBeInTheDocument();
      expect(screen.getByRole('tab', { name: 'MangoHud' })).toBeInTheDocument();
      expect(screen.getByRole('tab', { name: 'Optimizations' })).toBeInTheDocument();
      expect(screen.getByRole('tab', { name: 'Command Arguments' })).toBeInTheDocument();
      expect(screen.getByRole('tab', { name: 'Environment' })).toBeInTheDocument();
      expect(screen.getByRole('tab', { name: 'Offline' })).toBeInTheDocument();
    });

    expect(consoleErrorSpy).not.toHaveBeenCalled();
  });

  it('(c) forceMount — all tab panels remain in DOM when switching tabs', async () => {
    const user = userEvent.setup();

    renderSubTabs(makeSubTabsProps({ launchMethod: 'proton_run' }), {
      handlerOverrides: baseHandlerOverrides,
    });

    // Wait for tabs to be present
    await waitFor(() => {
      expect(screen.getByRole('tab', { name: 'Gamescope' })).toBeInTheDocument();
    });

    // Switch to Gamescope tab
    await user.click(screen.getByRole('tab', { name: 'Gamescope' }));

    const launchTabPanels = screen
      .getAllByRole('tabpanel', { hidden: true })
      .filter((panel) => panel.classList.contains('crosshook-subtab-content'));
    expect(launchTabPanels).toHaveLength(6);

    expect(consoleErrorSpy).not.toHaveBeenCalled();
  });

  it('(d) defaults to the first visible tab when no offline concern exists', async () => {
    renderSubTabs(makeSubTabsProps({ launchMethod: 'proton_run' }), {
      handlerOverrides: baseHandlerOverrides,
    });

    await waitFor(() => {
      expect(screen.getByRole('tab', { name: 'Optimizations' })).toHaveAttribute('data-state', 'active');
    });

    expect(consoleErrorSpy).not.toHaveBeenCalled();
  });

  it('(d) autoSwitchedRef guard: auto-switch does not fire again after manual tab change', async () => {
    const user = userEvent.setup();

    const warning = { message: 'warn', help: 'fix it', severity: 'warning' as const };
    const view = renderSubTabs(makeSubTabsProps({ launchMethod: 'proton_run' }), {
      handlerOverrides: {
        ...baseHandlerOverrides,
        launch_game: async () => ({
          ok: true,
          profile_name: 'test-profile',
          helper_log_path: null,
          warnings: [warning],
        }),
      },
    });

    await waitFor(() => {
      expect(screen.getByRole('tab', { name: 'Optimizations' })).toHaveAttribute('data-state', 'active');
    });

    // Manually switch to Environment tab
    await user.click(screen.getByRole('tab', { name: 'Environment' }));

    await waitFor(() => {
      expect(screen.getByRole('tab', { name: 'Environment' })).toHaveAttribute('data-state', 'active');
    });

    view.rerender(
      <SubTabsTestProviders>
        <LaunchSubTabsSeed launchWarningsTrigger={1} />
        <LaunchSubTabs {...makeSubTabsProps({ launchMethod: 'proton_run' })} />
      </SubTabsTestProviders>
    );

    await waitFor(() => {
      expect(screen.getByRole('tab', { name: 'Environment' })).toHaveAttribute('data-state', 'active');
    });

    expect(consoleErrorSpy).not.toHaveBeenCalled();
  });

  it('renders without errors for all three launch methods', async () => {
    const methods: LaunchMethod[] = ['native', 'proton_run', 'steam_applaunch'];

    for (const launchMethod of methods) {
      const { unmount } = renderSubTabs(makeSubTabsProps({ launchMethod }), {
        handlerOverrides: baseHandlerOverrides,
      });

      await waitFor(() => {
        expect(screen.getByRole('tablist', { name: 'Launch configuration sections' })).toBeInTheDocument();
      });

      unmount();
    }

    expect(consoleErrorSpy).not.toHaveBeenCalled();
  });
});
