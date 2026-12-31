import { useId } from 'react';
import type { GameProfile, LaunchMethod } from '../types';
import type { VersionCorrelationStatus } from '../types/version';
import { resolveArtAppId } from '../utils/art';
import { CustomEnvironmentVariablesSection } from './CustomEnvironmentVariablesSection';
import ProtonDbLookupCard from './ProtonDbLookupCard';
import { FieldRow } from './profile-form/FormFieldRow';
import { LauncherMetadataFields } from './profile-form/LauncherMetadataFields';
import { OptionalSection } from './profile-form/OptionalSection';
import { ProtonPathField } from './profile-form/ProtonPathField';
import { TrainerVersionSetField } from './profile-form/TrainerVersionSetField';
import { GameSection } from './profile-sections/GameSection';
import { ProfileIdentitySection } from './profile-sections/ProfileIdentitySection';
import { RunnerMethodSection } from './profile-sections/RunnerMethodSection';
import { RuntimeSection } from './profile-sections/RuntimeSection';
import { TrainerSection } from './profile-sections/TrainerSection';

export type { ProtonInstallOption } from '../types/proton';
export { formatProtonInstallLabel } from '../utils/proton';
export { deriveSteamClientInstallPath } from '../utils/steam';
export { parentDirectory, updateGameExecutablePath } from './profile-form/helpers';
export { FieldRow, LauncherMetadataFields, OptionalSection, ProtonPathField, TrainerVersionSetField };

type ProfileFormSectionsProps = {
  profileName: string;
  profile: GameProfile;
  launchMethod: LaunchMethod;
  protonInstalls: import('../types/proton').ProtonInstallOption[];
  protonInstallsError: string | null;
  reviewMode?: boolean;
  profileExists?: boolean;
  trainerVersion?: string | null;
  versionStatus?: VersionCorrelationStatus | null;
  onVersionSet?: () => void;
  onProfileNameChange: (value: string) => void;
  onUpdateProfile: (updater: (current: GameProfile) => GameProfile) => void;
};

export function ProfileFormSections(props: ProfileFormSectionsProps) {
  const {
    profileName,
    profile,
    launchMethod,
    protonInstalls,
    protonInstallsError,
    reviewMode = false,
    profileExists = false,
    trainerVersion = null,
    versionStatus = null,
    onVersionSet,
    onProfileNameChange,
    onUpdateProfile,
  } = props;
  const profileNamesListId = useId();
  const resolvedAppId = resolveArtAppId(profile);
  const showProtonDbLookup = launchMethod === 'steam_applaunch' || launchMethod === 'proton_run';
  const reviewModeNote = reviewMode ? (
    <p className="crosshook-help-text">
      Review mode keeps launch-critical fields expanded and collapses only empty optional overrides.
    </p>
  ) : null;

  const protonDbPanel = showProtonDbLookup ? (
    <div className="crosshook-protondb-panel">
      <ProtonDbLookupCard
        appId={resolvedAppId}
        trainerVersion={trainerVersion}
        versionContext={{ version_status: versionStatus }}
      />
    </div>
  ) : null;

  return (
    <div className="crosshook-profile-shell">
      {reviewModeNote}

      <ProfileIdentitySection
        profileName={profileName}
        profile={profile}
        onProfileNameChange={onProfileNameChange}
        onUpdateProfile={onUpdateProfile}
        reviewMode={reviewMode}
        profileExists={profileExists}
      />

      <GameSection
        profile={profile}
        onUpdateProfile={onUpdateProfile}
        reviewMode={reviewMode}
        launchMethod={launchMethod}
      />

      <RunnerMethodSection profile={profile} onUpdateProfile={onUpdateProfile} reviewMode={reviewMode} />

      <CustomEnvironmentVariablesSection
        profileName={profileName}
        customEnvVars={profile.launch.custom_env_vars}
        onUpdateProfile={onUpdateProfile}
        idPrefix={profileNamesListId}
      />

      <TrainerSection
        profile={profile}
        onUpdateProfile={onUpdateProfile}
        reviewMode={reviewMode}
        launchMethod={launchMethod}
        profileName={profileName}
        profileExists={profileExists}
        trainerVersion={trainerVersion}
        onVersionSet={onVersionSet}
      />

      <RuntimeSection
        profile={profile}
        onUpdateProfile={onUpdateProfile}
        reviewMode={reviewMode}
        launchMethod={launchMethod}
        protonInstalls={protonInstalls}
        protonInstallsError={protonInstallsError}
        protonDbPanel={protonDbPanel}
      />
    </div>
  );
}

export default ProfileFormSections;
