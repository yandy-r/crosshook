import * as Tabs from '@radix-ui/react-tabs';
import type { ReactNode } from 'react';
import type { GameProfile } from '../../types/profile';
import type { ProtonDbRecommendationGroup, ProtonDbSuggestionSet, SuggestionAcceptance } from '../../types/protondb';
import type { PendingProtonDbOverwrite } from '../../utils/protondb';
import { CustomEnvironmentVariablesSection } from '../CustomEnvironmentVariablesSection';
import { DashboardPanelSection } from '../layout/DashboardPanelSection';
import ProtonDbLookupCard from '../ProtonDbLookupCard';
import ProtonDbOverwriteConfirmation from '../ProtonDbOverwriteConfirmation';
import type { LaunchSubTabId } from './types';

interface EnvironmentTabContentProps {
  activeTab: LaunchSubTabId;
  profileName: string;
  customEnvVars?: Readonly<Record<string, string>>;
  onUpdateProfile: (updater: (current: GameProfile) => GameProfile) => void;
  onEnvironmentBlurAutoSave?: (
    trigger: 'key' | 'value',
    row: Readonly<{ key: string; value: string }>,
    nextEnvVars: Readonly<Record<string, string>>
  ) => void;
  /** Why the last Environment autosave wrote nothing (e.g. a conflict). */
  environmentSaveError?: string | null;
  showProtonDbLookup: boolean;
  steamAppId: string | undefined;
  trainerVersion?: string | null;
  onApplyProtonDbEnvVars: (group: ProtonDbRecommendationGroup) => void;
  applyingProtonDbGroupId: string | null;
  protonDbStatusMessage: string | null;
  pendingProtonDbOverwrite: PendingProtonDbOverwrite | null;
  onConfirmProtonDbOverwrite: (overwriteKeys: readonly string[]) => void;
  onCancelProtonDbOverwrite: () => void;
  onUpdateProtonDbResolution: (key: string, resolution: 'keep_current' | 'use_suggestion') => void;
  suggestionSet?: ProtonDbSuggestionSet | null;
  onAcceptSuggestion?: (acceptance: SuggestionAcceptance) => Promise<void>;
  onDismissSuggestion?: (suggestionKey: string) => void;
  /** Autosave chip — rendered in panel header actions when this tab is active. */
  chipSlot?: ReactNode;
}

export function EnvironmentTabContent({
  activeTab,
  profileName,
  customEnvVars,
  onUpdateProfile,
  onEnvironmentBlurAutoSave,
  environmentSaveError,
  showProtonDbLookup,
  steamAppId,
  trainerVersion,
  onApplyProtonDbEnvVars,
  applyingProtonDbGroupId,
  protonDbStatusMessage,
  pendingProtonDbOverwrite,
  onConfirmProtonDbOverwrite,
  onCancelProtonDbOverwrite,
  onUpdateProtonDbResolution,
  suggestionSet,
  onAcceptSuggestion,
  onDismissSuggestion,
  chipSlot,
}: EnvironmentTabContentProps) {
  return (
    <Tabs.Content
      value="environment"
      forceMount
      className="crosshook-subtab-content"
      style={{ display: activeTab === 'environment' ? undefined : 'none' }}
    >
      <div className="crosshook-subtab-content__inner">
        <DashboardPanelSection
          eyebrow="Environment"
          title="Custom Environment Variables"
          titleAs="h3"
          actions={chipSlot}
        >
          <CustomEnvironmentVariablesSection
            profileName={profileName}
            customEnvVars={customEnvVars ?? {}}
            onUpdateProfile={onUpdateProfile}
            idPrefix="launch-subtabs"
            onAutoSaveBlur={onEnvironmentBlurAutoSave}
          />

          {environmentSaveError ? (
            <p className="crosshook-danger" role="alert">
              {environmentSaveError}
            </p>
          ) : null}

          {showProtonDbLookup && steamAppId ? (
            <div className="crosshook-protondb-panel">
              <ProtonDbLookupCard
                appId={steamAppId}
                trainerVersion={trainerVersion ?? null}
                versionContext={null}
                onApplyEnvVars={onApplyProtonDbEnvVars}
                applyingGroupId={applyingProtonDbGroupId}
                suggestionSet={suggestionSet}
                onAcceptSuggestion={onAcceptSuggestion}
                onDismissSuggestion={onDismissSuggestion}
              />

              {protonDbStatusMessage ? (
                <p className="crosshook-help-text" role="status">
                  {protonDbStatusMessage}
                </p>
              ) : null}

              {pendingProtonDbOverwrite ? (
                <ProtonDbOverwriteConfirmation
                  pendingProtonDbOverwrite={pendingProtonDbOverwrite}
                  onUpdateProtonDbResolution={onUpdateProtonDbResolution}
                  onCancelProtonDbOverwrite={onCancelProtonDbOverwrite}
                  onConfirmProtonDbOverwrite={onConfirmProtonDbOverwrite}
                />
              ) : null}
            </div>
          ) : null}
        </DashboardPanelSection>
      </div>
    </Tabs.Content>
  );
}
