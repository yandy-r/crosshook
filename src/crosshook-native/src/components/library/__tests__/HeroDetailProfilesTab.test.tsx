import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { launchOptimizationsAutosaveDelayMs } from '@/hooks/profile/constants';
import { makeLibraryCardData, makeProfileDraft } from '@/test/fixtures';
import type { EnrichedProfileHealthReport } from '@/types/health';
import type { LibraryCardData, ProfileSummary } from '@/types/library';
import type { GameProfile, LaunchMethod } from '@/types/profile';
import { DEFAULT_GAMESCOPE_CONFIG } from '@/types/profile';
import { HeroDetailProfilesTab } from '../HeroDetailProfilesTab';

const profileContextMock = vi.fn();
const preferencesContextMock = vi.fn();
const callCommandMock = vi.fn();
const healthByNameMock = vi.fn<() => Partial<Record<string, EnrichedProfileHealthReport>>>();

const selectProfileSpy = vi.fn();
const persistProfileDraftSpy = vi.fn();
const updateProfileSpy = vi.fn();
const setProfileNameSpy = vi.fn();

vi.mock('@/context/ProfileContext', () => ({
  useProfileContext: () => profileContextMock(),
}));

vi.mock('@/context/PreferencesContext', () => ({
  usePreferencesContext: () => preferencesContextMock(),
}));

vi.mock('@/lib/ipc', () => ({
  callCommand: (...args: unknown[]) => callCommandMock(...args),
}));

// ---------------------------------------------------------------------------
// Prop-capturing OnboardingWizard stub
// Captures the latest props passed to the wizard so tests can assert on seed,
// mode, and callback behaviour without rendering the real wizard.
// ---------------------------------------------------------------------------
let lastWizardProps: Record<string, unknown> = {};

vi.mock('@/components/OnboardingWizard', () => ({
  OnboardingWizard: (props: Record<string, unknown>) => {
    lastWizardProps = props;
    return props.open ? <div role="dialog">Onboarding Wizard</div> : null;
  },
}));

vi.mock('@/components/profile-sections/ProfileIdentitySection', () => ({
  ProfileIdentitySection: () => <div>Identity Section</div>,
}));

vi.mock('@/components/profile-sections/RuntimeSection', () => ({
  RuntimeSection: () => <div>Runtime Section</div>,
}));

vi.mock('@/components/profile-sections/GameSection', () => ({
  GameSection: () => <div>Game Section</div>,
}));

vi.mock('@/components/profile-sections/MediaSection', () => ({
  MediaSection: () => <div>Media Section</div>,
}));

vi.mock('@/components/profile-sections/RunnerMethodSection', () => ({
  RunnerMethodSection: () => <div>Runner Method Section</div>,
}));

vi.mock('@/components/profile-sections/TrainerSection', () => ({
  TrainerSection: () => <div>Trainer Section</div>,
}));

vi.mock('@/components/profile-sections/GameMetadataBar', () => ({
  GameMetadataBar: () => null,
}));

vi.mock('@/components/GamescopeConfigPanel', () => ({
  GamescopeConfigPanel: () => <div>Gamescope Panel</div>,
}));

vi.mock('@/components/PrefixDepsPanel', () => ({
  PrefixDepsPanel: () => <div>Prefix Deps Panel</div>,
}));

vi.mock('@/context/ProfileHealthContext', () => ({
  useProfileHealthContext: () => ({
    healthByName: healthByNameMock(),
    staleInfoByName: {},
    cachedSnapshots: {},
    trendByName: {},
    summary: null,
    loading: false,
    error: null,
    batchValidate: vi.fn(),
    revalidateSingle: vi.fn(),
  }),
}));

vi.mock('@/hooks/profile/useProfileActions', () => ({
  useProfileActions: () => ({
    canSave: false,
    canDelete: false,
    canDuplicate: false,
    canRename: false,
    canPreview: false,
    canExportCommunity: false,
    canViewHistory: false,
    previewing: false,
    previewError: null,
    showProfilePreview: false,
    profilePreviewContent: '',
    handlePreviewProfile: vi.fn(),
    handleCloseProfilePreview: vi.fn(),
    exportingCommunity: false,
    communityExportError: null,
    communityExportSuccess: null,
    handleExportCommunityProfile: vi.fn(),
    handleSave: vi.fn(),
    showHistoryPanel: false,
    setShowHistoryPanel: vi.fn(),
    canConfirmRename: false,
    dismissHealthBanner: vi.fn(),
    dismissRenameToast: vi.fn(),
    handleRenameConfirm: vi.fn(),
    healthBannerDismissed: false,
    pendingRename: null,
    renameError: null,
    renameInputRef: { current: null },
    renameNameTrimmed: '',
    renameToast: null,
    renameToastDismissed: false,
    renameValue: '',
    setPendingRename: vi.fn(),
    setRenameValue: vi.fn(),
    undoRename: vi.fn(),
  }),
}));

vi.mock('@/components/library/profiles/HeroProfileActionsBar', () => ({
  HeroProfileActionsBar: () => null,
}));

vi.mock('@/components/library/profiles/HeroProfileEditorSections', () => ({
  HeroProfileEditorSections: (props: {
    launcherExportSlot?: import('react').ReactNode;
    runtimeSectionRef?: import('react').RefObject<HTMLDivElement>;
  }) => (
    <div data-testid="hero-profile-editor-sections">
      <div ref={props.runtimeSectionRef} data-testid="hero-detail-runtime-section" />
      {props.launcherExportSlot ?? null}
    </div>
  ),
}));

vi.mock('@/components/LauncherExport', () => ({
  LauncherExport: () => <div data-testid="launcher-export-panel">LauncherExport</div>,
}));

vi.mock('@/hooks/useCapabilityGate', () => ({
  useCapabilityGate: () => ({ state: 'available' }),
}));

vi.mock('@/hooks/useTrainerTypeCatalog', () => ({
  useTrainerTypeCatalog: () => ({
    catalog: [],
    labels: {},
    error: null,
    selectOptions: [],
  }),
}));

vi.mock('@/components/library/profiles/useProfilesPageProton', () => ({
  useProfilesPageProton: () => ({
    suggestion: null,
    suggestionDismissed: false,
    suggestionInstallError: null,
    protonUp: { installing: false },
    handleInstallSuggestedVersion: vi.fn(),
    hasWritableInstallRoot: true,
    setSuggestionDismissed: vi.fn(),
    protonInstalls: [],
    protonInstallsError: null,
  }),
}));

type ProfileContextState = {
  profile: GameProfile;
  profileName: string;
  selectedProfile: string;
  profiles: string[];
  dirty: boolean;
  saving: boolean;
  error: string | null;
  selectProfile: typeof selectProfileSpy;
  updateProfile: typeof updateProfileSpy;
  setProfileName: typeof setProfileNameSpy;
  persistProfileDraft: typeof persistProfileDraftSpy;
  steamClientInstallPath: string;
  // Additional fields consumed by HeroDetailProfilesTab
  targetHomePath: string;
  pendingDelete: null;
  deleting: boolean;
  duplicating: boolean;
  renaming: boolean;
  duplicateProfile: ReturnType<typeof vi.fn>;
  confirmDelete: ReturnType<typeof vi.fn>;
  executeDelete: ReturnType<typeof vi.fn>;
  cancelDelete: ReturnType<typeof vi.fn>;
  fetchConfigHistory: ReturnType<typeof vi.fn>;
  fetchConfigDiff: ReturnType<typeof vi.fn>;
  rollbackConfig: ReturnType<typeof vi.fn>;
  markKnownGood: ReturnType<typeof vi.fn>;
};

const card1: ProfileSummary = {
  name: 'card1',
  gameName: 'Synthetic Quest',
  steamAppId: '9999001',
  networkIsolation: false,
};

const card2: ProfileSummary = {
  name: 'card2',
  gameName: 'Synthetic Quest',
  steamAppId: '9999001',
  networkIsolation: false,
};

const summary: LibraryCardData = makeLibraryCardData({
  name: card1.name,
  gameName: card1.gameName,
  steamAppId: card1.steamAppId,
  networkIsolation: card1.networkIsolation,
});

let contextState: ProfileContextState;
let consoleErrorSpy: ReturnType<typeof vi.spyOn>;

function buildContextState(overrides: Partial<ProfileContextState> = {}): ProfileContextState {
  const selectedProfile = overrides.selectedProfile ?? card1.name;
  const profileName = overrides.profileName ?? selectedProfile;

  return {
    profile: makeProfileDraft({
      game: {
        name: profileName,
        executable_path: '',
      },
    }),
    profileName,
    selectedProfile,
    profiles: [card1.name, card2.name],
    dirty: false,
    saving: false,
    error: null,
    selectProfile: selectProfileSpy,
    updateProfile: updateProfileSpy,
    setProfileName: setProfileNameSpy,
    persistProfileDraft: persistProfileDraftSpy,
    steamClientInstallPath: '/home/devuser/.steam/steam',
    targetHomePath: '/home/devuser',
    pendingDelete: null,
    deleting: false,
    duplicating: false,
    renaming: false,
    duplicateProfile: vi.fn().mockResolvedValue(undefined),
    confirmDelete: vi.fn().mockResolvedValue(undefined),
    executeDelete: vi.fn().mockResolvedValue(undefined),
    cancelDelete: vi.fn(),
    fetchConfigHistory: vi.fn().mockResolvedValue([]),
    fetchConfigDiff: vi.fn().mockResolvedValue({}),
    rollbackConfig: vi.fn().mockResolvedValue({}),
    markKnownGood: vi.fn().mockResolvedValue(undefined),
    ...overrides,
  };
}

function renderProfilesTab(props: Partial<React.ComponentProps<typeof HeroDetailProfilesTab>> = {}) {
  return render(
    <HeroDetailProfilesTab
      summary={summary}
      profileList={[card1, card2]}
      loadState="ready"
      profileError={null}
      {...props}
    />
  );
}

describe('HeroDetailProfilesTab', () => {
  beforeEach(() => {
    vi.useRealTimers();
    vi.clearAllMocks();
    lastWizardProps = {};

    healthByNameMock.mockReturnValue({});
    contextState = buildContextState();
    profileContextMock.mockImplementation(() => contextState);
    preferencesContextMock.mockReturnValue({
      defaultSteamClientInstallPath: '/home/devuser/.steam/steam',
    });
    persistProfileDraftSpy.mockResolvedValue({ ok: true });
    selectProfileSpy.mockResolvedValue(undefined);
    callCommandMock.mockImplementation(async (name: string) => {
      if (name === 'profile_load') {
        return makeProfileDraft();
      }
      if (name === 'list_launch_history_for_profile') {
        return [
          {
            operation_id: 'launch-1',
            launch_method: 'steam',
            status: 'success',
            started_at: '2025-01-01T00:00:00.000Z',
            finished_at: '2025-01-01T00:01:00.000Z',
            exit_code: 0,
            signal: null,
            severity: null,
            failure_mode: null,
          },
        ];
      }
      if (name === 'list_proton_installs') {
        return [];
      }
      throw new Error(`Unhandled command: ${name}`);
    });
    consoleErrorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
  });

  afterEach(() => {
    expect(consoleErrorSpy).not.toHaveBeenCalled();
    consoleErrorSpy.mockRestore();
  });

  it('builds Steam Launch Options from the profile draft and shows the direct Proton warning when the runner changes', async () => {
    const profile = makeProfileDraft();
    const steamProfile = {
      ...profile,
      steam: { ...profile.steam, app_id: '12345' },
      launch: { ...profile.launch, method: 'steam_applaunch' as const },
    };
    contextState = buildContextState({ profile: steamProfile });
    const changed = Promise.withResolvers<string>();
    const handler = callCommandMock.getMockImplementation();
    callCommandMock.mockImplementation(async (name: string, args: { customEnvVars?: Record<string, string> }) => {
      if (name === 'build_steam_launch_options_command') {
        return args.customEnvVars?.SteamDeck === '0' ? changed.promise : 'SteamDeck=1 %command%';
      }
      return handler?.(name, args);
    });
    const props = { summary, profileList: [card1, card2], loadState: 'ready' as const, profileError: null };
    const view = render(<HeroDetailProfilesTab {...props} />);

    const panel = screen.getByRole('region', { name: 'Steam launch options' });
    expect(await within(panel).findByText('SteamDeck=1 %command%')).toBeInTheDocument();
    expect(callCommandMock).toHaveBeenCalledWith('build_steam_launch_options_command', {
      enabledOptionIds: steamProfile.launch.optimizations.enabled_option_ids,
      customEnvVars: steamProfile.launch.custom_env_vars,
      gamescope: steamProfile.launch.gamescope ?? null,
      enabledArgumentIds: steamProfile.launch.command_arguments.enabled_argument_ids,
      customCommandArgs: steamProfile.launch.command_arguments.custom_args,
    });
    expect(screen.queryByText(/Use Steam App Launch/)).not.toBeInTheDocument();

    const editedLaunch = {
      ...steamProfile.launch,
      optimizations: { ...steamProfile.launch.optimizations, enabled_option_ids: ['use_gamemode' as const] },
      custom_env_vars: { SteamDeck: '0' },
      gamescope: { ...DEFAULT_GAMESCOPE_CONFIG, ...steamProfile.launch.gamescope, enabled: true },
      command_arguments: { enabled_argument_ids: [], custom_args: ['--name=two words'] },
    };
    contextState = buildContextState({ profile: { ...steamProfile, launch: editedLaunch } });
    view.rerender(<HeroDetailProfilesTab {...props} />);
    expect(within(panel).getByText('Generating…')).toBeInTheDocument();
    expect(within(panel).queryByRole('button', { name: 'Copy' })).not.toBeInTheDocument();
    expect(callCommandMock).toHaveBeenCalledWith('build_steam_launch_options_command', {
      enabledOptionIds: ['use_gamemode'],
      customEnvVars: { SteamDeck: '0' },
      gamescope: editedLaunch.gamescope,
      enabledArgumentIds: [],
      customCommandArgs: ['--name=two words'],
    });

    changed.resolve('SteamDeck=0 gamescope -- gamemoderun %command% "--name=two words"');
    expect(await within(panel).findByText(/SteamDeck=0 gamescope/)).toBeInTheDocument();

    contextState = buildContextState({
      profile: { ...steamProfile, launch: { ...steamProfile.launch, method: 'proton_run' } },
    });
    view.rerender(<HeroDetailProfilesTab {...props} />);
    expect(screen.getByText(/Use Steam App Launch/)).toHaveTextContent('steam_applaunch');
    expect(screen.queryByRole('region', { name: 'Steam launch options' })).not.toBeInTheDocument();
  });

  it('autosaves dirty profile drafts after the debounce without firing immediately', async () => {
    contextState = buildContextState({ dirty: true });

    renderProfilesTab();

    expect(persistProfileDraftSpy).not.toHaveBeenCalled();

    await waitFor(
      () => {
        expect(persistProfileDraftSpy).toHaveBeenCalledWith(card1.name, expect.any(Object));
      },
      { timeout: 1000 }
    );
  });

  it('selects another profile card and reflects the selected card after context rerender', async () => {
    const user = userEvent.setup();
    const view = renderProfilesTab();

    await user.click(screen.getByRole('button', { name: /card2/i }));

    expect(selectProfileSpy).toHaveBeenCalledWith(card2.name);

    contextState = buildContextState({ selectedProfile: card2.name, profileName: card2.name });
    view.rerender(
      <HeroDetailProfilesTab summary={summary} profileList={[card1, card2]} loadState="ready" profileError={null} />
    );

    expect(screen.getByRole('heading', { name: card2.name })).toBeInTheDocument();
  });

  it('shows the health badge from context on each profile card that has a report', () => {
    healthByNameMock.mockReturnValue({
      [card2.name]: {
        name: card2.name,
        status: 'broken',
        launch_method: 'proton_run',
        issues: [],
        checked_at: '2025-01-01T00:00:00.000Z',
        metadata: null,
      },
    });

    renderProfilesTab();

    const badge = { name: 'Health status: Broken' };
    expect(within(screen.getByRole('button', { name: /card2/i })).getByRole('img', badge)).toBeInTheDocument();
    expect(within(screen.getByRole('button', { name: /card1/i })).queryByRole('img')).not.toBeInTheDocument();
    // The card's own label hides its content from screen readers, so the badge has to be its description.
    const descriptionId = screen.getByRole('button', { name: /card2/i }).getAttribute('aria-describedby') ?? '';
    const description = document.getElementById(descriptionId);
    expect(description && within(description).getByRole('img', badge)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /card1/i })).not.toHaveAttribute('aria-describedby');
  });

  it('aligns singleton profile selection to the current game on mount', async () => {
    contextState = buildContextState({
      selectedProfile: 'unrelated-profile',
      profileName: 'unrelated-profile',
      profiles: ['unrelated-profile', card1.name],
    });

    renderProfilesTab({ profileList: [card1] });

    await waitFor(() => {
      expect(selectProfileSpy).toHaveBeenCalledWith(summary.name);
    });
  });

  it('selects a native button card from keyboard activation', async () => {
    const user = userEvent.setup();
    renderProfilesTab();

    const cardButton = screen.getByRole('button', { name: /card2/i });
    cardButton.focus();
    await user.keyboard('{Enter}');

    expect(selectProfileSpy).toHaveBeenCalledWith(card2.name);
  });

  it('pauses autosave during rename when draft name no longer matches selected profile', async () => {
    contextState = buildContextState({
      dirty: true,
      selectedProfile: card1.name,
      profileName: 'renamed-card',
    });

    renderProfilesTab();

    await new Promise((resolve) => window.setTimeout(resolve, launchOptimizationsAutosaveDelayMs + 100));

    expect(persistProfileDraftSpy).not.toHaveBeenCalled();
  });

  it('flushes a dirty saved profile before switching cards', async () => {
    const user = userEvent.setup();
    contextState = buildContextState({ dirty: true });

    renderProfilesTab();

    await user.click(screen.getByRole('button', { name: /card2/i }));

    await waitFor(() => {
      expect(persistProfileDraftSpy).toHaveBeenCalledWith(card1.name, expect.any(Object));
      expect(selectProfileSpy).toHaveBeenCalledWith(card2.name);
    });

    const persistCallOrder = persistProfileDraftSpy.mock.invocationCallOrder[0];
    const selectCard2CallOrder =
      selectProfileSpy.mock.invocationCallOrder[selectProfileSpy.mock.calls.findIndex(([name]) => name === card2.name)];

    expect(persistCallOrder).toBeLessThan(selectCard2CallOrder);
  });

  it('triggers autosave after runner-method change mutates the profile draft', async () => {
    // Start with a dirty profile to simulate an in-flight edit caused by a
    // runner-method change. The autosave fires after launchOptimizationsAutosaveDelayMs.
    contextState = buildContextState({
      dirty: true,
      profile: makeProfileDraft({
        launch: {
          method: 'proton_run' as LaunchMethod,
          optimizations: { enabled_option_ids: [] },
          custom_env_vars: {},
        },
      }),
    });

    renderProfilesTab();

    expect(persistProfileDraftSpy).not.toHaveBeenCalled();

    await waitFor(
      () => {
        expect(persistProfileDraftSpy).toHaveBeenCalledWith(card1.name, expect.any(Object));
      },
      { timeout: 1000 }
    );
  });

  it('shows the LauncherExport panel slot when launch method supports it and profile exists', () => {
    contextState = buildContextState({
      profile: makeProfileDraft({
        launch: {
          method: 'proton_run' as LaunchMethod,
          optimizations: { enabled_option_ids: [] },
          custom_env_vars: {},
        },
      }),
    });

    renderProfilesTab();

    expect(screen.getByTestId('launcher-export-panel')).toBeInTheDocument();
  });

  it('loads Proton installs from the effective Steam path when a settings default overrides the profile path', async () => {
    contextState = buildContextState({
      steamClientInstallPath: '/mnt/secondary-library/Steam',
      profile: makeProfileDraft({
        launch: {
          method: 'steam_applaunch' as LaunchMethod,
          optimizations: { enabled_option_ids: [] },
          custom_env_vars: {},
        },
      }),
    });
    preferencesContextMock.mockReturnValue({
      defaultSteamClientInstallPath: '/home/devuser/.steam/steam',
    });

    renderProfilesTab();

    await waitFor(() => {
      expect(callCommandMock).toHaveBeenCalledWith('list_proton_installs', {
        steamClientInstallPath: '/home/devuser/.steam/steam',
      });
    });
  });

  it('scrolls the runtime section into view when requested and consumes the target', async () => {
    const onScrollTargetConsumed = vi.fn();
    const scrollIntoViewSpy = vi.spyOn(window.HTMLElement.prototype, 'scrollIntoView').mockImplementation(() => {});

    try {
      renderProfilesTab({ scrollTarget: 'runtime', onScrollTargetConsumed });

      await waitFor(() => {
        expect(scrollIntoViewSpy).toHaveBeenCalledWith({ behavior: 'smooth', block: 'start' });
        expect(onScrollTargetConsumed).toHaveBeenCalledTimes(1);
      });
    } finally {
      scrollIntoViewSpy.mockRestore();
    }
  });

  it('does not render the LauncherExport panel when launch method is native', () => {
    contextState = buildContextState({
      profile: makeProfileDraft({
        launch: {
          method: 'native' as LaunchMethod,
          optimizations: { enabled_option_ids: [] },
          custom_env_vars: {},
        },
      }),
    });

    renderProfilesTab();

    expect(screen.queryByTestId('launcher-export-panel')).not.toBeInTheDocument();
  });

  it('shows the loading state while profile load is in progress', () => {
    renderProfilesTab({ loadState: 'loading' });

    expect(screen.getByText(/loading profile details/i)).toBeInTheDocument();
  });

  it('shows the error state when profile load fails', () => {
    renderProfilesTab({ loadState: 'error', profileError: 'Profile not found' });

    expect(screen.getByText(/profile not found/i)).toBeInTheDocument();
  });

  it('shows the select-a-profile prompt when no singleton owns the game', () => {
    contextState = buildContextState({
      selectedProfile: 'unrelated',
      profileName: 'unrelated',
    });

    renderProfilesTab({ profileList: [card1] });

    expect(screen.getByRole('status')).toHaveTextContent(/select a profile card/i);
  });

  // ---------------------------------------------------------------------------
  // Create-profile flow (headline acceptance criterion)
  // ---------------------------------------------------------------------------

  describe('create-profile flow via OnboardingWizard', () => {
    it('creation without navigation: wizard closes, selectProfile called, editor still mounted', async () => {
      const user = userEvent.setup();
      renderProfilesTab();

      // The editor pane should be visible (profile is selected)
      expect(screen.getByTestId('hero-profile-editor-sections')).toBeInTheDocument();

      // Open the wizard via "+ New"
      await user.click(screen.getByRole('button', { name: /\+ new/i }));
      expect(screen.getByRole('dialog')).toBeInTheDocument();

      // Simulate wizard completing with a new profile name
      const onComplete = lastWizardProps.onComplete as (name?: string) => void;
      act(() => {
        onComplete('BrandNewProfile');
      });

      // Wizard dialog is gone
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();

      // selectProfile was called with the new name — no navigation occurred
      expect(selectProfileSpy).toHaveBeenCalledWith('BrandNewProfile');

      // The editor section is still in the DOM (tab did not unmount / navigate away)
      expect(screen.getByTestId('hero-profile-editor-sections')).toBeInTheDocument();
    });

    it('cancellation: wizard closes, prior selection restored, editor unchanged, no persist call', async () => {
      const user = userEvent.setup();
      // card1 is the active selection
      renderProfilesTab();

      await user.click(screen.getByRole('button', { name: /\+ new/i }));
      expect(screen.getByRole('dialog')).toBeInTheDocument();

      // Dismiss the wizard
      const onDismiss = lastWizardProps.onDismiss as () => void;
      act(() => {
        onDismiss();
      });

      // Wizard is closed
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();

      // selectProfile called with the prior selection to restore it
      expect(selectProfileSpy).toHaveBeenCalledWith(card1.name);

      // persistProfileDraft was never called during the open/dismiss cycle
      expect(persistProfileDraftSpy).not.toHaveBeenCalled();

      // Editor pane is still rendered
      expect(screen.getByTestId('hero-profile-editor-sections')).toBeInTheDocument();
    });

    it('seed correctness: wizard receives createSeed matching the tab summary', async () => {
      const user = userEvent.setup();
      renderProfilesTab();

      await user.click(screen.getByRole('button', { name: /\+ new/i }));

      expect(lastWizardProps.open).toBe(true);

      const seed = lastWizardProps.createSeed as Record<string, unknown>;
      expect(seed).toBeDefined();
      // gameName from summary fixture
      expect(seed.gameName).toBe(summary.gameName);
      // steamAppId is the numeric string from the fixture
      expect(seed.steamAppId).toBe(summary.steamAppId);
    });

    it('smoke: wizard stays open when onComplete is never called', async () => {
      const user = userEvent.setup();
      renderProfilesTab();

      await user.click(screen.getByRole('button', { name: /\+ new/i }));

      // onComplete is never invoked — wizard remains open
      expect(screen.getByRole('dialog')).toBeInTheDocument();
      expect(lastWizardProps.open).toBe(true);
    });
  });
});
