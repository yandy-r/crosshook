import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { formatInvokeError } from '@/hooks/profile/formatInvokeError';
import { callCommand } from '@/lib/ipc';
import type { CommunityImportPreview } from '../hooks/useCommunityProfiles';
import type { LaunchPreview, LaunchValidationIssue } from '../types';
import type { GameProfile } from '../types/profile';
import { configuredLaunchMethod, requestProfileLaunch } from '../utils/launch';
import AutoResolveStep from './community-import/AutoResolveStep';
import {
  LAUNCH_SETTINGS_REVIEW_DESCRIPTION,
  LAUNCH_SETTINGS_REVIEW_TITLE,
  LaunchSettingsReview,
} from './community-import/LaunchSettingsReview';
import { launchSettingsReview } from './community-import/launch-settings';
import ManualAdjustmentStep from './community-import/ManualAdjustmentStep';
import ProfileDetailsStep from './community-import/ProfileDetailsStep';
import SummaryBar from './community-import/SummaryBar';
import type {
  CommunityImportResolutionSummary,
  ProfileUpdateHandler,
  SteamAutoPopulateRequest,
  SteamAutoPopulateResult,
} from './community-import/types';
import { isStrictLaunchValidationIssue, MISSING_GAME_PATH_ISSUE, normalizeProfile } from './community-import/utils';
import ValidationStep from './community-import/ValidationStep';
import WizardStepper from './community-import/WizardStepper';
import ProfileReviewModal from './ProfileReviewModal';

const STEP_LABELS = ['Profile Details', 'Auto-Resolve', 'Manual Adjustment', 'Validate & Save'] as const;

interface CommunityImportWizardModalProps {
  open: boolean;
  draft: CommunityImportPreview | null;
  saving: boolean;
  onClose: () => void;
  onSave: (profileName: string, profile: GameProfile, summary: CommunityImportResolutionSummary) => Promise<void>;
}

export function CommunityImportWizardModal({ open, draft, saving, onClose, onSave }: CommunityImportWizardModalProps) {
  const [loadedDraft, setLoadedDraft] = useState<CommunityImportPreview | null>(null);
  const [step, setStep] = useState(0);
  const [profileName, setProfileName] = useState('');
  const [profile, setProfile] = useState<GameProfile | null>(null);
  const [steamClientInstallPath, setSteamClientInstallPath] = useState('');
  const [autoPopulateResult, setAutoPopulateResult] = useState<SteamAutoPopulateResult | null>(null);
  const [autoPopulateError, setAutoPopulateError] = useState<string | null>(null);
  const [autoPopulating, setAutoPopulating] = useState(false);
  const [autoResolvedFields, setAutoResolvedFields] = useState<Set<string>>(new Set());
  const [validationIssues, setValidationIssues] = useState<LaunchValidationIssue[]>([]);
  const [validationError, setValidationError] = useState<string | null>(null);
  const [validating, setValidating] = useState(false);
  const [initialPathValues, setInitialPathValues] = useState<Record<string, string>>({});
  const reviewHeading = useRef<HTMLHeadingElement>(null);
  const cancelButton = useRef<HTMLButtonElement>(null);
  const draftGeneration = useRef(0);
  // A new source can arrive before the effect has reset the previous draft's fields.
  const showingDraft = open && draft !== null && loadedDraft === draft;

  useEffect(() => {
    if (!open || !draft) {
      setLoadedDraft(null);
      return;
    }

    setStep(0);
    const normalizedProfile = normalizeProfile(draft.profile);
    setLoadedDraft(draft);
    setProfileName(draft.profile_name);
    setProfile(normalizedProfile);
    setAutoPopulateResult(null);
    setAutoPopulateError(null);
    setAutoPopulating(false);
    setAutoResolvedFields(new Set());
    setValidationIssues([]);
    setValidationError(null);
    setValidating(false);
    setInitialPathValues({
      game_path: normalizedProfile.game.executable_path,
      app_id: normalizedProfile.steam.app_id,
      compatdata_path: normalizedProfile.steam.compatdata_path,
      proton_path: normalizedProfile.steam.proton_path,
      prefix_path: normalizedProfile.runtime.prefix_path,
    });

    return () => {
      draftGeneration.current += 1;
    };
  }, [draft, open]);

  useEffect(() => {
    if (!open) {
      return;
    }

    let active = true;
    void callCommand<string>('default_steam_client_install_path')
      .then((value) => {
        if (active) {
          setSteamClientInstallPath(value);
        }
      })
      .catch(() => {
        if (active) {
          setSteamClientInstallPath('');
        }
      });

    return () => {
      active = false;
    };
  }, [open]);

  const runAutoPopulate = useCallback(async () => {
    if (!profile) {
      return;
    }

    const generation = draftGeneration.current;
    setAutoPopulating(true);
    setAutoPopulateError(null);
    setValidationIssues([]);
    setValidationError(null);

    try {
      const response = await callCommand<SteamAutoPopulateResult>('auto_populate_steam', {
        request: {
          game_path: profile.game.executable_path,
          steam_client_install_path: steamClientInstallPath,
        } satisfies SteamAutoPopulateRequest,
      });
      if (generation !== draftGeneration.current) return;
      setAutoPopulateResult(response);

      setProfile((currentProfile) => {
        if (!currentProfile) {
          return currentProfile;
        }
        const nextProfile = normalizeProfile({ ...currentProfile });
        const resolvedAdds: string[] = [];

        if (
          response.app_id_state === 'Found' &&
          response.app_id.trim().length > 0 &&
          nextProfile.steam.app_id.trim().length === 0
        ) {
          nextProfile.steam = { ...nextProfile.steam, app_id: response.app_id };
          resolvedAdds.push('app_id');
        }
        if (
          response.compatdata_state === 'Found' &&
          response.compatdata_path.trim().length > 0 &&
          nextProfile.steam.compatdata_path.trim().length === 0
        ) {
          nextProfile.steam = { ...nextProfile.steam, compatdata_path: response.compatdata_path };
          if (nextProfile.runtime.prefix_path.trim().length === 0) {
            nextProfile.runtime = { ...nextProfile.runtime, prefix_path: response.compatdata_path };
            resolvedAdds.push('prefix_path');
          }
          resolvedAdds.push('compatdata_path');
        }
        if (
          response.proton_state === 'Found' &&
          response.proton_path.trim().length > 0 &&
          nextProfile.steam.proton_path.trim().length === 0
        ) {
          nextProfile.steam = { ...nextProfile.steam, proton_path: response.proton_path };
          resolvedAdds.push('proton_path');
        }

        if (resolvedAdds.length > 0) {
          setAutoResolvedFields((prev) => {
            const nextResolved = new Set(prev);
            for (const key of resolvedAdds) {
              nextResolved.add(key);
            }
            return nextResolved;
          });
        }
        return nextProfile;
      });
    } catch (error) {
      if (generation !== draftGeneration.current) return;
      setAutoPopulateError(formatInvokeError(error));
      setAutoPopulateResult(null);
    } finally {
      if (generation === draftGeneration.current) setAutoPopulating(false);
    }
  }, [profile, steamClientInstallPath]);

  useEffect(() => {
    if (!showingDraft || !profile || step !== 1) {
      return;
    }
    void runAutoPopulate();
    // Auto-run once when entering step 2.
  }, [showingDraft, step, profile, runAutoPopulate]);

  const validateDraft = useCallback(async (): Promise<LaunchValidationIssue[]> => {
    if (!profile) {
      return [];
    }

    if (!profile.game.executable_path.trim()) {
      setValidationError(null);
      setValidationIssues([MISSING_GAME_PATH_ISSUE]);
      return [MISSING_GAME_PATH_ISSUE];
    }

    const generation = draftGeneration.current;
    setValidating(true);
    setValidationError(null);
    try {
      const request = await requestProfileLaunch({ draft: profile });
      if (generation !== draftGeneration.current) return [];
      if (!request) {
        setValidationIssues([MISSING_GAME_PATH_ISSUE]);
        return [MISSING_GAME_PATH_ISSUE];
      }
      const preview = await callCommand<LaunchPreview>('preview_launch', { request });
      if (generation !== draftGeneration.current) return [];
      setValidationIssues(preview.validation.issues);
      return preview.validation.issues;
    } catch (error) {
      if (generation !== draftGeneration.current) return [];
      const message = formatInvokeError(error);
      setValidationError(message);
      setValidationIssues([]);
      return [];
    } finally {
      if (generation === draftGeneration.current) setValidating(false);
    }
  }, [profile]);

  useEffect(() => {
    if (!showingDraft || step !== 3 || !profile) {
      return;
    }
    void validateDraft();
  }, [
    showingDraft,
    step,
    profile?.game.executable_path,
    profile?.steam.app_id,
    profile?.steam.compatdata_path,
    profile?.steam.proton_path,
    profile?.runtime.prefix_path,
    validateDraft,
    profile,
  ]);

  const fatalCount = validationIssues.filter((issue) => issue.severity === 'fatal').length;
  const warningCount = validationIssues.filter((issue) => issue.severity === 'warning').length;

  const unresolvedCount = useMemo(() => {
    if (!profile) {
      return 0;
    }
    const requiredPaths = [
      profile.game.executable_path,
      profile.steam.app_id,
      profile.steam.compatdata_path,
      profile.steam.proton_path,
      profile.runtime.prefix_path,
    ];
    return requiredPaths.filter((value) => value.trim().length === 0).length;
  }, [profile]);

  const hasManualAdjustments = useMemo(() => {
    if (!profile) {
      return false;
    }
    return (
      profile.game.executable_path !== initialPathValues.game_path ||
      profile.steam.app_id !== initialPathValues.app_id ||
      profile.steam.compatdata_path !== initialPathValues.compatdata_path ||
      profile.steam.proton_path !== initialPathValues.proton_path ||
      profile.runtime.prefix_path !== initialPathValues.prefix_path
    );
  }, [initialPathValues, profile]);

  const canMoveForward = profile !== null && profileName.trim().length > 0;
  const canSave = profile !== null && profileName.trim().length > 0 && fatalCount === 0 && !saving && !validating;
  const reviewEntries = useMemo(() => (profile ? launchSettingsReview(profile, 'wizard') : []), [profile]);
  const finalStep = showingDraft && step === 3;
  const reviewingLaunchSettings = finalStep && reviewEntries.length > 0;

  useEffect(() => {
    if (finalStep) (reviewHeading.current ?? cancelButton.current)?.focus();
  }, [finalStep]);

  function closeWizard() {
    if (saving) return;
    draftGeneration.current += 1;
    setValidating(false);
    onClose();
  }

  async function saveProfile() {
    if (!profile || !canSave) return;
    const generation = draftGeneration.current;
    setValidationError(null);
    setValidating(true);
    cancelButton.current?.focus();
    try {
      const request = await requestProfileLaunch({ draft: profile });
      if (generation !== draftGeneration.current) return;
      if (!request) {
        setValidationIssues([MISSING_GAME_PATH_ISSUE]);
        return;
      }
      await callCommand<void>('validate_launch', { request });
      if (generation !== draftGeneration.current) return;
      await onSave(profileName.trim(), profile, {
        autoResolvedCount: autoResolvedFields.size,
        unresolvedCount,
      });
    } catch (error) {
      if (generation !== draftGeneration.current) return;
      if (isStrictLaunchValidationIssue(error)) {
        setValidationIssues([error]);
      } else {
        setValidationError(formatInvokeError(error));
      }
    } finally {
      if (generation === draftGeneration.current) setValidating(false);
    }
  }

  const applyProfileUpdate: ProfileUpdateHandler = (updater) => {
    setProfile((current) => (current ? updater(current) : current));
    setValidationIssues([]);
    setValidationError(null);
  };

  const renderStepBody = () => {
    if (!profile || !draft) {
      return null;
    }

    if (step === 0) {
      return (
        <ProfileDetailsStep
          draft={draft}
          profile={profile}
          profileName={profileName}
          launchMethod={configuredLaunchMethod(profile.launch.method) ?? 'native'}
          onProfileNameChange={setProfileName}
        />
      );
    }

    if (step === 1) {
      return (
        <AutoResolveStep
          autoPopulating={autoPopulating}
          autoPopulateError={autoPopulateError}
          autoPopulateResult={autoPopulateResult}
          autoResolvedCount={autoResolvedFields.size}
          canRun={profile.game.executable_path.trim().length > 0}
          onRunAutoPopulate={() => void runAutoPopulate()}
        />
      );
    }

    if (step === 2) {
      return <ManualAdjustmentStep profile={profile} onProfileChange={applyProfileUpdate} />;
    }

    return (
      <div className="crosshook-community-import-wizard__stack">
        {reviewingLaunchSettings && (
          <div className="crosshook-community-import-wizard__stack">
            <h3 ref={reviewHeading} tabIndex={-1}>
              {LAUNCH_SETTINGS_REVIEW_TITLE}
            </h3>
            <p>{LAUNCH_SETTINGS_REVIEW_DESCRIPTION}</p>
            <LaunchSettingsReview entries={reviewEntries} />
          </div>
        )}
        <ValidationStep
          fatalCount={fatalCount}
          warningCount={warningCount}
          validationIssues={validationIssues}
          validationError={validationError}
          validating={validating}
          onValidate={() => void validateDraft()}
        />
      </div>
    );
  };

  const footer = (
    <div className="crosshook-community-import-wizard__footer-actions">
      <button
        ref={cancelButton}
        type="button"
        className="crosshook-button crosshook-button--secondary"
        onClick={closeWizard}
        disabled={saving}
      >
        Cancel
      </button>
      {step > 0 ? (
        <button
          type="button"
          className="crosshook-button crosshook-button--secondary"
          onClick={() => setStep((current) => Math.max(0, current - 1))}
          disabled={saving || validating}
        >
          Back
        </button>
      ) : null}
      {step < STEP_LABELS.length - 1 ? (
        <button
          key="next"
          type="button"
          className="crosshook-button"
          onClick={() => setStep((current) => Math.min(STEP_LABELS.length - 1, current + 1))}
          disabled={!canMoveForward || saving}
        >
          Next
        </button>
      ) : (
        <button
          key="save"
          type="button"
          className="crosshook-button"
          onClick={() => void saveProfile()}
          disabled={!canSave}
        >
          {saving ? 'Saving...' : reviewingLaunchSettings ? 'Confirm & Save Profile' : 'Save Imported Profile'}
        </button>
      )}
    </div>
  );

  const summaryProfile = profile;

  return (
    <ProfileReviewModal
      open={showingDraft && summaryProfile !== null}
      title="Community Import Wizard"
      statusLabel={`Step ${step + 1} of ${STEP_LABELS.length}`}
      statusTone={fatalCount > 0 ? 'warning' : 'neutral'}
      profileName={profileName || draft?.profile_name || ''}
      executablePath={summaryProfile?.game?.executable_path ?? ''}
      prefixPath={summaryProfile?.runtime?.prefix_path ?? ''}
      helperLogPath={draft?.source_path ?? ''}
      description="Review profile metadata, auto-resolve local paths, adjust unresolved values, validate, then save."
      onClose={closeWizard}
      footer={footer}
    >
      <div className="crosshook-community-import-wizard">
        <WizardStepper labels={STEP_LABELS} currentStep={step} />
        {renderStepBody()}
        <SummaryBar
          autoResolvedCount={autoResolvedFields.size}
          hasManualAdjustments={hasManualAdjustments}
          unresolvedCount={unresolvedCount}
        />
      </div>
    </ProfileReviewModal>
  );
}

export default CommunityImportWizardModal;
