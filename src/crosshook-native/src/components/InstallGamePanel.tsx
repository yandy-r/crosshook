import * as Tabs from '@radix-ui/react-tabs';
import { type ReactNode, useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useProfileContext } from '../context/ProfileContext';
import { useInstallGame } from '../hooks/useInstallGame';
import { useProtonInstalls } from '../hooks/useProtonInstalls';
import type { InstallProfileReviewPayload, ProfileReviewSource } from '../types/install';
import type { GameProfile } from '../types/profile';
import { configuredLaunchMethod } from '../utils/launch';
import { bundledOptimizationTomlKey } from '../utils/launchOptimizationPresets';
import { CustomEnvironmentVariablesSection } from './CustomEnvironmentVariablesSection';
import { InstallReviewSummary } from './install/InstallReviewSummary';
import { prefixStateLabel } from './install/installLabels';
import { evaluateInstallRequiredFields } from './install/installValidation';
import { DashboardPanelSection } from './layout/DashboardPanelSection';
import { MediaSection } from './profile-sections/MediaSection';
import { ProfileIdentitySection } from './profile-sections/ProfileIdentitySection';
import { RunnerMethodSection } from './profile-sections/RunnerMethodSection';
import { RuntimeSection } from './profile-sections/RuntimeSection';
import { TrainerSection } from './profile-sections/TrainerSection';
import { InstallField } from './ui/InstallField';
import { WizardPresetPicker } from './wizard/WizardPresetPicker';

type InstallFlowTabId = 'identity' | 'runtime' | 'trainer' | 'media' | 'installer_review';

const INSTALL_FLOW_TAB_LABELS: Record<InstallFlowTabId, string> = {
  identity: 'Identity & Game',
  runtime: 'Runtime',
  trainer: 'Trainer',
  media: 'Media',
  installer_review: 'Installer & Review',
};

const objectWithHasOwn = Object as ObjectConstructor & {
  hasOwn(target: object, key: PropertyKey): boolean;
};

function hasOwnKey(target: object, key: PropertyKey): boolean {
  return objectWithHasOwn.hasOwn(target, key);
}

function isInstallFlowTabId(value: string): value is InstallFlowTabId {
  return hasOwnKey(INSTALL_FLOW_TAB_LABELS, value);
}

function InstallFlowTabContent({
  value,
  activeTab,
  tabLabel,
  children,
}: {
  value: InstallFlowTabId;
  activeTab: InstallFlowTabId;
  tabLabel: string;
  children: ReactNode;
}) {
  return (
    <Tabs.Content
      value={value}
      forceMount
      className="crosshook-subtab-content"
      style={{ display: activeTab === value ? undefined : 'none' }}
      aria-label={tabLabel}
    >
      {children}
    </Tabs.Content>
  );
}

interface InstallGamePanelProps {
  onOpenProfileReview: (payload: InstallProfileReviewPayload) => undefined | Promise<boolean>;
  onRequestInstallAction?: (action: 'retry' | 'reset') => boolean | Promise<boolean>;
}

export function InstallGamePanel({ onOpenProfileReview, onRequestInstallAction }: InstallGamePanelProps) {
  const {
    profileName,
    setProfileName,
    draftProfile,
    updateDraftProfile,
    installerInputs,
    updateInstallerInputs,
    validation,
    stage,
    result,
    reviewProfile,
    error,
    defaultPrefixPath,
    defaultPrefixPathState,
    defaultPrefixPathError,
    candidateOptions,
    isRunningInstaller,
    isResolvingDefaultPrefixPath,
    setInstalledExecutablePath,
    startInstall,
    reset,
    actionLabel,
    statusText,
    hintText,
  } = useInstallGame();

  const { bundledOptimizationPresets } = useProfileContext();
  const { installs: protonInstalls, error: protonInstallsError } = useProtonInstalls();

  useLayoutEffect(() => {
    if (draftProfile.launch.method !== 'native') {
      return;
    }
    updateDraftProfile((current) => ({
      ...current,
      launch: { ...current.launch, method: 'proton_run' },
      steam: { ...current.steam, enabled: false },
    }));
  }, [draftProfile.launch.method, updateDraftProfile]);

  const launchMethod = configuredLaunchMethod(draftProfile.launch.method) ?? 'native';
  const installFlowTabs = useMemo(() => {
    const all: InstallFlowTabId[] = ['identity', 'runtime', 'trainer', 'media', 'installer_review'];
    const visible = launchMethod === 'native' ? all.filter((id) => id !== 'trainer') : all;
    return visible.map((id) => ({ id, label: INSTALL_FLOW_TAB_LABELS[id] }));
  }, [launchMethod]);

  const [activeInstallTab, setActiveInstallTab] = useState<InstallFlowTabId>('identity');
  const installRequiredHintId = useId();

  useEffect(() => {
    if (launchMethod === 'native' && activeInstallTab === 'trainer') {
      setActiveInstallTab('media');
    }
  }, [launchMethod, activeInstallTab]);

  useEffect(() => {
    const ids = installFlowTabs.map((t) => t.id);
    if (!ids.includes(activeInstallTab)) {
      setActiveInstallTab(ids.includes('identity') ? 'identity' : (ids[0] ?? 'identity'));
    }
  }, [installFlowTabs, activeInstallTab]);

  const installValidation = useMemo(
    () =>
      evaluateInstallRequiredFields({
        profileName,
        profile: draftProfile,
        launchMethod,
        installerPath: installerInputs.installer_path,
      }),
    [profileName, draftProfile, launchMethod, installerInputs.installer_path]
  );

  const firstMissingField = useMemo(() => {
    const id = installValidation.firstMissingId;
    if (!id) {
      return null;
    }
    return installValidation.fields.find((field) => field.id === id) ?? null;
  }, [installValidation]);

  const applyBundledPresetToDraft = useCallback(
    async (presetId: string): Promise<void> => {
      const preset = bundledOptimizationPresets.find((candidate) => candidate.preset_id === presetId);
      if (!preset) return;
      const key = bundledOptimizationTomlKey(preset.preset_id);
      updateDraftProfile((current) => ({
        ...current,
        launch: {
          ...current.launch,
          optimizations: {
            ...current.launch.optimizations,
            enabled_option_ids: [...preset.enabled_option_ids],
          },
          presets: {
            ...(current.launch.presets ?? {}),
            [key]: {
              enabled_option_ids: [...preset.enabled_option_ids],
            },
          },
          active_preset: key,
        },
      }));
    },
    [bundledOptimizationPresets, updateDraftProfile]
  );

  const applySavedPresetToDraft = useCallback(
    async (presetName: string): Promise<void> => {
      const trimmed = presetName.trim();
      if (trimmed.length === 0) return;
      updateDraftProfile((current) => {
        const target = current.launch.presets?.[trimmed];
        if (!target) return current;
        return {
          ...current,
          launch: {
            ...current.launch,
            optimizations: {
              ...current.launch.optimizations,
              enabled_option_ids: [...(target.enabled_option_ids ?? [])],
            },
            active_preset: trimmed,
          },
        };
      });
    },
    [updateDraftProfile]
  );

  const logPath = result?.helper_log_path ?? '';
  const reviewableInstallResult = result?.succeeded === true && reviewProfile !== null ? result : null;
  const canReviewGeneratedProfile = reviewableInstallResult !== null && reviewProfile !== null;
  const lastAutoOpenReviewKeyRef = useRef<string | null>(null);

  const openReviewPayload = useCallback(
    (source: ProfileReviewSource) => {
      if (reviewableInstallResult === null || reviewProfile === null) {
        return;
      }

      const generatedProfile: GameProfile = { ...reviewProfile };

      void onOpenProfileReview({
        source,
        profileName: reviewableInstallResult.profile_name.trim() || profileName.trim(),
        generatedProfile,
        candidateOptions,
        helperLogPath: logPath,
        message: reviewableInstallResult.message,
      });
    },
    [candidateOptions, logPath, onOpenProfileReview, profileName, reviewProfile, reviewableInstallResult]
  );

  useEffect(() => {
    if (reviewableInstallResult === null || reviewProfile === null) {
      lastAutoOpenReviewKeyRef.current = null;
      return;
    }

    const autoOpenReviewKey = [
      reviewableInstallResult.profile_name.trim(),
      reviewableInstallResult.helper_log_path.trim(),
      reviewableInstallResult.message.trim(),
    ].join('::');

    if (lastAutoOpenReviewKeyRef.current === autoOpenReviewKey) {
      return;
    }

    lastAutoOpenReviewKeyRef.current = autoOpenReviewKey;
    openReviewPayload('install-complete');
  }, [openReviewPayload, reviewableInstallResult, reviewProfile]);

  const visibleSteps = [
    'identity',
    'runtime',
    ...(launchMethod !== 'native' ? ['trainer'] : []),
    'media',
    'installer_review',
  ];
  const stepNumber = Object.fromEntries(visibleSteps.map((key, idx) => [key, idx + 1]));

  return (
    <section className="crosshook-install-shell" aria-label="Install game flow">
      <div className="crosshook-install-shell__content">
        <Tabs.Root
          className="crosshook-install-flow-tabs"
          value={activeInstallTab}
          onValueChange={(value) => setActiveInstallTab(isInstallFlowTabId(value) ? value : 'identity')}
        >
          <Tabs.List className="crosshook-subtab-row" aria-label="Install flow sections">
            {installFlowTabs.map(({ id, label }) => (
              <Tabs.Trigger
                key={id}
                value={id}
                className={`crosshook-subtab${activeInstallTab === id ? ' crosshook-subtab--active' : ''}`}
              >
                {label}
              </Tabs.Trigger>
            ))}
          </Tabs.List>

          <InstallFlowTabContent
            value="identity"
            activeTab={activeInstallTab}
            tabLabel={INSTALL_FLOW_TAB_LABELS.identity}
          >
            <DashboardPanelSection
              eyebrow={`Step ${stepNumber.identity}`}
              title="Identity & Game"
              summary="Name the profile and set the game executable path."
              titleAs="h3"
              className="crosshook-install-flow-section"
            >
              <ProfileIdentitySection
                profileName={profileName}
                profile={draftProfile}
                onProfileNameChange={setProfileName}
                onUpdateProfile={updateDraftProfile}
              />
              <RunnerMethodSection profile={draftProfile} onUpdateProfile={updateDraftProfile} hideNative />
            </DashboardPanelSection>
          </InstallFlowTabContent>

          <InstallFlowTabContent
            value="runtime"
            activeTab={activeInstallTab}
            tabLabel={INSTALL_FLOW_TAB_LABELS.runtime}
          >
            <DashboardPanelSection
              eyebrow={`Step ${stepNumber.runtime}`}
              title="Runtime"
              summary="Choose the Proton version and Wine prefix for this install."
              titleAs="h3"
              className="crosshook-install-flow-section"
            >
              <RuntimeSection
                profile={draftProfile}
                onUpdateProfile={updateDraftProfile}
                launchMethod={launchMethod}
                protonInstalls={protonInstalls}
                protonInstallsError={protonInstallsError}
              />
              <p className="crosshook-help-text">
                {prefixStateLabel(defaultPrefixPathState)}
                {defaultPrefixPath.trim().length > 0 ? ` Suggested default prefix: ${defaultPrefixPath}` : null}
                {defaultPrefixPathError ? ` ${defaultPrefixPathError}` : null}
              </p>
            </DashboardPanelSection>
          </InstallFlowTabContent>

          {launchMethod !== 'native' ? (
            <InstallFlowTabContent
              value="trainer"
              activeTab={activeInstallTab}
              tabLabel={INSTALL_FLOW_TAB_LABELS.trainer}
            >
              <DashboardPanelSection
                eyebrow={`Step ${stepNumber.trainer}`}
                title="Trainer"
                summary="Optionally attach a trainer executable to launch alongside the game."
                titleAs="h3"
                className="crosshook-install-flow-section"
              >
                <TrainerSection
                  profile={draftProfile}
                  onUpdateProfile={updateDraftProfile}
                  launchMethod={launchMethod}
                  profileName={profileName}
                  profileExists={false}
                />
              </DashboardPanelSection>
            </InstallFlowTabContent>
          ) : null}

          <InstallFlowTabContent value="media" activeTab={activeInstallTab} tabLabel={INSTALL_FLOW_TAB_LABELS.media}>
            <DashboardPanelSection
              eyebrow={`Step ${stepNumber.media}`}
              title="Media"
              summary="Set cover art and background images for the library card."
              titleAs="h3"
              className="crosshook-install-flow-section"
            >
              <MediaSection profile={draftProfile} onUpdateProfile={updateDraftProfile} launchMethod={launchMethod} />
            </DashboardPanelSection>
          </InstallFlowTabContent>

          <InstallFlowTabContent
            value="installer_review"
            activeTab={activeInstallTab}
            tabLabel={INSTALL_FLOW_TAB_LABELS.installer_review}
          >
            <DashboardPanelSection
              eyebrow={`Step ${stepNumber.installer_review}`}
              title="Installer & Review"
              summary="Pick the installer media, apply launch presets, and run the install."
              titleAs="h3"
              className="crosshook-install-flow-section"
            >
              <div className="crosshook-install-section">
                <div className="crosshook-install-section-title">Installer Media</div>
                <InstallField
                  label="Installer EXE"
                  value={installerInputs.installer_path}
                  onChange={(value) => updateInstallerInputs('installer_path', value)}
                  placeholder="/mnt/media/setup.exe"
                  browseLabel="Browse"
                  browseTitle="Select Installer Executable"
                  browseFilters={[{ name: 'Windows Executable', extensions: ['exe'] }]}
                  helpText="Choose the installer media, not the final game executable."
                  error={validation.fieldErrors.installer_path}
                />
              </div>

              <WizardPresetPicker
                bundledPresets={bundledOptimizationPresets}
                savedPresetNames={Object.keys(draftProfile.launch.presets ?? {})}
                activePresetKey={draftProfile.launch.active_preset ?? ''}
                busy={false}
                onApplyBundled={applyBundledPresetToDraft}
                onSelectSaved={applySavedPresetToDraft}
              />

              <CustomEnvironmentVariablesSection
                profileName={profileName}
                customEnvVars={draftProfile.launch.custom_env_vars ?? {}}
                onUpdateProfile={updateDraftProfile}
                idPrefix="install-env"
              />

              <InstallReviewSummary
                installation={{
                  stage,
                  statusText,
                  hintText,
                  error,
                  generalError: validation.generalError,
                  candidateOptions,
                  currentExecutablePath: draftProfile.game.executable_path,
                  onSelectCandidate: setInstalledExecutablePath,
                  onFinalExecutableChange: setInstalledExecutablePath,
                  finalExecutableError: validation.fieldErrors.installed_game_executable_path,
                  helperLogPath: logPath,
                  isRunningInstaller,
                  defaultPrefixPathState,
                  candidateCount: candidateOptions.length,
                }}
                validation={installValidation}
              />
            </DashboardPanelSection>
          </InstallFlowTabContent>
        </Tabs.Root>
      </div>

      <div className="crosshook-install-shell__footer crosshook-route-footer">
        <div className="crosshook-install-shell__actions">
          <button
            type="button"
            className="crosshook-button"
            disabled={isRunningInstaller || isResolvingDefaultPrefixPath || !installValidation.isReady}
            aria-describedby={!installValidation.isReady ? installRequiredHintId : undefined}
            onClick={async () => {
              const shouldProceed = await Promise.resolve(onRequestInstallAction?.('retry') ?? true);
              if (!shouldProceed) {
                return;
              }

              await startInstall();
            }}
          >
            {actionLabel}
          </button>
          <button
            type="button"
            className="crosshook-button crosshook-button--secondary"
            onClick={async () => {
              const shouldProceed = await Promise.resolve(onRequestInstallAction?.('reset') ?? true);
              if (!shouldProceed) {
                return;
              }

              reset();
            }}
          >
            Reset Form
          </button>
          <div className="crosshook-help-text crosshook-install-shell__actions-guidance">
            {isResolvingDefaultPrefixPath
              ? 'Resolving the suggested prefix path before install.'
              : 'The generated profile stays editable until the modal save step.'}
          </div>
          {reviewableInstallResult !== null ? (
            <button
              type="button"
              className="crosshook-button crosshook-button--secondary"
              disabled={!canReviewGeneratedProfile}
              onClick={() => openReviewPayload('manual-verify')}
            >
              Open Review Modal
            </button>
          ) : null}
          {!installValidation.isReady ? (
            <span id={installRequiredHintId} className="crosshook-help-text">
              {firstMissingField
                ? `Complete required fields (first missing: ${firstMissingField.label}).`
                : 'Complete required fields before installing.'}
            </span>
          ) : null}
        </div>
      </div>
    </section>
  );
}

export default InstallGamePanel;
