import { type MutableRefObject, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { subscribeEvent } from '@/lib/events';
import { parseProfilesChanged } from '@/lib/profileEvents';
import type {
  BundledOptimizationPreset,
  ConfigDiffResult,
  ConfigRevisionSummary,
  ConfigRollbackResult,
  GameProfile,
  LaunchAutoSaveStatus,
} from '../types';
import type { LaunchOptimizationId } from '../types/launch-optimizations';
import type { ProfilesChangedPayload } from '../types/profile-events';
import {
  buildConflictMatrix,
  buildOptionsById,
  type OptimizationCatalogPayload,
  type OptimizationEntry,
} from '../utils/optimization-catalog';

// Stable empty fallbacks prevent new object references on each render when catalog is null,
// which would otherwise cascade into useProfileCrud / useProfileLaunchAutosave dependency loops.
const EMPTY_OPTIONS_BY_ID: Record<string, OptimizationEntry> = {};
const EMPTY_CONFLICT_MATRIX: Record<string, readonly string[]> = {};

import { formatInvokeError } from '@/hooks/profile/formatInvokeError';
import { type PersistEnvironment, type SavedEnvironment, usePersistEnvironment } from './profile/usePersistEnvironment';
import {
  type PendingDelete as PendingDeleteType,
  type PersistProfileDraftResult as PersistProfileDraftResultType,
  type PersistProfileDraft as PersistProfileDraftType,
  type RenameProfileResult as RenameProfileResultType,
  useProfileCrud,
} from './profile/useProfileCrud';
import { useProfileHistory } from './profile/useProfileHistory';
import { useProfileLaunchAutosave } from './profile/useProfileLaunchAutosave';
import { useLaunchOptimizationCatalog } from './useLaunchOptimizationCatalog';

export type PendingDelete = PendingDeleteType;
export type PersistProfileDraftResult = PersistProfileDraftResultType;
export type PersistProfileDraft = PersistProfileDraftType;
export type RenameProfileResult = RenameProfileResultType;

export interface UseProfileResult {
  profiles: string[];
  favoriteProfiles: string[];
  selectedProfile: string;
  profileName: string;
  profile: GameProfile;
  dirty: boolean;
  loading: boolean;
  saving: boolean;
  deleting: boolean;
  error: string | null;
  profileExists: boolean;
  pendingDelete: PendingDelete | null;
  launchOptimizationsStatus: LaunchAutoSaveStatus;
  gamescopeAutoSaveStatus: LaunchAutoSaveStatus;
  trainerGamescopeAutoSaveStatus: LaunchAutoSaveStatus;
  mangoHudAutoSaveStatus: LaunchAutoSaveStatus;
  commandArgumentsAutoSaveStatus: LaunchAutoSaveStatus;
  /** True while any config-history IPC call is in flight. */
  historyLoading: boolean;
  /** Error message from the most recent config-history operation; null when none. */
  historyError: string | null;
  setProfileName: (name: string) => void;
  /**
   * Loads a profile into the editor / active state. Mirrors `loadProfile`.
   *
   * The optional `loadOptions.collectionId` triggers Rust-side merge of that
   * collection's launch defaults via `effective_profile_with`. **EDITOR SAFETY**:
   * Callers that edit a profile MUST NOT pass `collectionId` — the editor must always
   * see the raw storage profile so saves don't persist a merged view.
   */
  selectProfile: (
    name: string,
    loadOptions?: {
      collectionId?: string;
      loadErrorContext?: string;
      throwOnFailure?: boolean;
    }
  ) => Promise<void>;
  /**
   * True once any named `selectProfile`/`loadProfile` request has started, set
   * synchronously before the first await. Lets ProfileContext keep the startup
   * auto-load from racing an in-flight user-initiated load.
   */
  selectionRequestedRef: MutableRefObject<boolean>;
  hydrateProfile: (name: string, profile: GameProfile) => void;
  updateProfile: (updater: (current: GameProfile) => GameProfile) => void;
  updateLaunchSetting: (updater: (current: GameProfile) => GameProfile) => void;
  toggleLaunchOptimization: (optionId: LaunchOptimizationId, nextEnabled: boolean) => void;
  toggleCommandArgument: (argumentId: string, nextEnabled: boolean) => void;
  updateCommandArgumentsCustomArgs: (customArgs: readonly string[]) => void;
  /** Persists switching the active named optimization preset (requires presets in profile TOML). */
  switchLaunchOptimizationPreset: (presetName: string) => Promise<void>;
  /** GPU vendor presets from the app catalog (metadata DB); empty when metadata is off. */
  bundledOptimizationPresets: BundledOptimizationPreset[];
  /** Applies a bundled preset: writes `launch.presets.bundled/<id>` and activates it. */
  applyBundledOptimizationPreset: (presetId: string) => Promise<void>;
  /** Saves current checkbox selection as a new user preset and activates it. */
  saveManualOptimizationPreset: (presetDisplayName: string) => Promise<void>;
  /** True while apply/save bundled or manual preset IPC is in flight. */
  optimizationPresetActionBusy: boolean;
  saveProfile: () => Promise<void>;
  /** Duplicates the named profile on the backend and auto-selects the new copy. */
  duplicateProfile: (sourceName: string) => Promise<void>;
  /** True while a duplication IPC call is in-flight. */
  duplicating: boolean;
  /** Renames an existing profile on the backend, refreshes the list, and selects the new name. */
  renameProfile: (oldName: string, newName: string) => Promise<RenameProfileResult>;
  /** True while a rename IPC call is in-flight. */
  renaming: boolean;
  persistProfileDraft: PersistProfileDraft;
  /** Saves only the Environment record (Environment blur autosave), checked against the last persisted record. */
  persistEnvironment: PersistEnvironment;
  /** The stored Environment record as last loaded or saved by this editor (runtime-only). */
  savedEnvironment: SavedEnvironment;
  /**
   * Records the stored Environment record after a write made elsewhere in this
   * editor (e.g. a ProtonDB accept), derived from the record the editor knew.
   */
  recordSavedEnvironment: (
    update: (current: Readonly<Record<string, string>>) => Readonly<Record<string, string>>
  ) => void;
  confirmDelete: (name: string) => Promise<void>;
  executeDelete: () => Promise<void>;
  cancelDelete: () => void;
  refreshProfiles: () => Promise<void>;
  toggleFavorite: (name: string, favorite: boolean) => Promise<void>;
  /** Returns the revision history for the named profile, newest-first. */
  fetchConfigHistory: (profileName: string, limit?: number) => Promise<ConfigRevisionSummary[]>;
  /** Returns a unified diff between a stored revision and the current profile state (or a second revision). */
  fetchConfigDiff: (profileName: string, revisionId: number, rightRevisionId?: number) => Promise<ConfigDiffResult>;
  /** Restores a stored revision, refreshes profile and health state on success. */
  rollbackConfig: (profileName: string, revisionId: number) => Promise<ConfigRollbackResult>;
  /** Marks a stored revision as the last known-good config for the profile. */
  markKnownGood: (profileName: string, revisionId: number) => Promise<void>;
  /** The runtime optimization catalog from the backend, or null while loading. */
  catalog: OptimizationCatalogPayload | null;
  /** True while the optimization catalog is being fetched from the backend. */
  catalogLoading: boolean;
}

interface UseProfileOptions {
  autoSelectFirstProfile?: boolean;
}

export function useProfile(options: UseProfileOptions = {}): UseProfileResult {
  const { catalog, loading: catalogLoading } = useLaunchOptimizationCatalog();
  const catalogLoaded = catalog !== null;
  const optionsById = useMemo(() => (catalog ? buildOptionsById(catalog.entries) : EMPTY_OPTIONS_BY_ID), [catalog]);
  const conflictMatrix = useMemo(
    () => (catalog ? buildConflictMatrix(catalog.entries) : EMPTY_CONFLICT_MATRIX),
    [catalog]
  );

  const setLastSavedProfileSnapshotRef = useRef<(profile: GameProfile) => void>(() => {});
  const clearAutosaveTimersRef = useRef<() => void>(() => {});
  const enqueueProfileWriteRef = useRef<import('./profile/useProfileCrud').EnqueueProfileWrite | undefined>(undefined);
  const flushPendingLaunchSectionSavesRef = useRef<
    import('./profile/useProfileCrud').FlushPendingLaunchSectionSaves | undefined
  >(undefined);

  // Stable wrappers that call through refs. useCallback with [] ensures these never
  // change identity across renders — inline arrows would cause loadProfile to recreate
  // on every render cycle, leading to an infinite setState loop via InspectorSelectionContext.
  // The stored Environment record as the editor last loaded or saved it. A new
  // object on every snapshot, so the Environment autosave re-reads its
  // expected record even when the values did not change.
  const [savedEnvironment, setSavedEnvironment] = useState<SavedEnvironment>(() => ({ customEnvVars: {} }));
  // Bumped whenever the stored record is learned from outside an Environment
  // autosave (load, reload, manual save, ProtonDB accept), so a slower
  // autosave result never replaces that newer record.
  const savedEnvironmentGenRef = useRef(0);
  const setLastSavedProfileSnapshot = useCallback((nextProfile: GameProfile) => {
    setLastSavedProfileSnapshotRef.current(nextProfile);
    savedEnvironmentGenRef.current += 1;
    setSavedEnvironment({ customEnvVars: { ...nextProfile.launch.custom_env_vars } });
  }, []);
  const clearAutosaveTimers = useCallback(() => clearAutosaveTimersRef.current(), []);
  const enqueueProfileWrite = useCallback(<T>(fn: () => Promise<T>): Promise<T> => {
    const enqueue = enqueueProfileWriteRef.current;
    return enqueue ? enqueue(fn) : fn();
  }, []);
  const flushPendingLaunchSectionSaves = useCallback(async (nameForSave: string): Promise<void> => {
    await flushPendingLaunchSectionSavesRef.current?.(nameForSave);
  }, []);

  const crud = useProfileCrud({
    optionsById,
    catalogLoaded,
    autoSelectFirstProfile: options.autoSelectFirstProfile ?? true,
    setLastSavedProfileSnapshot,
    clearAutosaveTimers,
    enqueueProfileWrite,
    flushPendingLaunchSectionSaves,
  });

  const launchAutosave = useProfileLaunchAutosave({
    profile: crud.profile,
    profileName: crud.profileName,
    selectedProfile: crud.selectedProfile,
    hasExistingSavedProfile: crud.hasExistingSavedProfile,
    optionsById,
    catalogLoaded,
    conflictMatrix,
    setProfile: crud.setProfile,
    setDirty: crud.setDirty,
    setError: crud.setError,
  });

  setLastSavedProfileSnapshotRef.current = launchAutosave.setLastSavedProfileSnapshot;
  clearAutosaveTimersRef.current = launchAutosave.clearAutosaveTimers;
  enqueueProfileWriteRef.current = launchAutosave.enqueueLaunchProfileWrite;
  flushPendingLaunchSectionSavesRef.current = launchAutosave.flushPendingLaunchSectionSaves;

  // Successful Environment writes update the shared stored record too, so an
  // Environment autosave that remounts (e.g. a tab switch) is checked against
  // this editor's own last write, not the record from the last load. A result
  // is dropped when the profile was switched or a newer record was learned
  // while the write waited in the profile write queue.
  const selectedProfileNameRef = useRef(crud.selectedProfile);
  selectedProfileNameRef.current = crud.selectedProfile;
  const recordSavedEnvironment = useCallback(
    (update: (current: Readonly<Record<string, string>>) => Readonly<Record<string, string>>) => {
      savedEnvironmentGenRef.current += 1;
      setSavedEnvironment((current) => ({ customEnvVars: { ...update(current.customEnvVars) } }));
    },
    []
  );
  const persistEnvironmentSection = usePersistEnvironment({ enqueueProfileWrite, setError: crud.setError });
  const persistEnvironment = useCallback<PersistEnvironment>(
    async (name, customEnvVars, expected) => {
      const generation = savedEnvironmentGenRef.current;
      const result = await persistEnvironmentSection(name, customEnvVars, expected);
      if (
        result.ok &&
        generation === savedEnvironmentGenRef.current &&
        selectedProfileNameRef.current.trim() === name.trim()
      ) {
        setSavedEnvironment({ customEnvVars: { ...result.customEnvVars } });
      }
      return result;
    },
    [persistEnvironmentSection]
  );

  const history = useProfileHistory({ loadProfile: crud.loadProfile });

  const { refreshProfiles, loadFavorites, setError } = crud;

  const refreshProfilesRef = useRef(refreshProfiles);
  const loadFavoritesRef = useRef(loadFavorites);
  const setErrorRef = useRef(setError);
  refreshProfilesRef.current = refreshProfiles;
  loadFavoritesRef.current = loadFavorites;
  setErrorRef.current = setError;

  // Run the initial list/favorites fetch once on mount. `refreshProfiles` changes
  // identity when `selectedProfile` updates (e.g. after the startup report auto-loads
  // a profile), and re-running this effect would call `refreshProfiles` again with an
  // empty list, wiping the auto-loaded profile state.
  useEffect(() => {
    void refreshProfilesRef.current().catch((err: unknown) => {
      setErrorRef.current(formatInvokeError(err));
    });
    void loadFavoritesRef.current();
  }, []);

  useEffect(() => {
    let active = true;
    const unlistenPromise = subscribeEvent<ProfilesChangedPayload | null>('profiles-changed', (event) => {
      if (!active) {
        return;
      }

      // Favorite toggles only touch the favorites list; malformed payloads (null)
      // resync both. Editor drafts are never reloaded off this event.
      if (parseProfilesChanged(event.payload)?.reason.kind !== 'favorite_toggled') {
        void refreshProfiles().catch((err: unknown) => {
          setError(formatInvokeError(err));
        });
      }
      void loadFavorites();
    });

    return () => {
      active = false;
      void unlistenPromise.then((unlisten) => unlisten());
    };
  }, [loadFavorites, refreshProfiles, setError]);

  return {
    profiles: crud.profiles,
    favoriteProfiles: crud.favoriteProfiles,
    selectedProfile: crud.selectedProfile,
    profileName: crud.profileName,
    profile: crud.profile,
    dirty: crud.dirty,
    loading: crud.loading,
    saving: crud.saving,
    deleting: crud.deleting,
    duplicating: crud.duplicating,
    renaming: crud.renaming,
    error: crud.error,
    profileExists: crud.profileExists,
    pendingDelete: crud.pendingDelete,
    launchOptimizationsStatus: launchAutosave.launchOptimizationsStatus,
    gamescopeAutoSaveStatus: launchAutosave.gamescopeAutoSaveStatus,
    trainerGamescopeAutoSaveStatus: launchAutosave.trainerGamescopeAutoSaveStatus,
    mangoHudAutoSaveStatus: launchAutosave.mangoHudAutoSaveStatus,
    commandArgumentsAutoSaveStatus: launchAutosave.commandArgumentsAutoSaveStatus,
    historyLoading: history.historyLoading,
    historyError: history.historyError,
    setProfileName: crud.setProfileName,
    selectProfile: crud.loadProfile,
    selectionRequestedRef: crud.selectionRequestedRef,
    hydrateProfile: crud.hydrateProfile,
    updateProfile: crud.updateProfile,
    updateLaunchSetting: crud.updateLaunchSetting,
    toggleLaunchOptimization: launchAutosave.toggleLaunchOptimization,
    toggleCommandArgument: launchAutosave.toggleCommandArgument,
    updateCommandArgumentsCustomArgs: launchAutosave.updateCommandArgumentsCustomArgs,
    switchLaunchOptimizationPreset: launchAutosave.switchLaunchOptimizationPreset,
    bundledOptimizationPresets: launchAutosave.bundledOptimizationPresets,
    applyBundledOptimizationPreset: launchAutosave.applyBundledOptimizationPreset,
    saveManualOptimizationPreset: launchAutosave.saveManualOptimizationPreset,
    optimizationPresetActionBusy: launchAutosave.optimizationPresetActionBusy,
    saveProfile: crud.saveProfile,
    duplicateProfile: crud.duplicateProfile,
    renameProfile: crud.renameProfile,
    persistProfileDraft: crud.persistProfileDraft,
    persistEnvironment,
    savedEnvironment,
    recordSavedEnvironment,
    confirmDelete: crud.confirmDelete,
    executeDelete: crud.executeDelete,
    cancelDelete: crud.cancelDelete,
    refreshProfiles: crud.refreshProfiles,
    toggleFavorite: crud.toggleFavorite,
    fetchConfigHistory: history.fetchConfigHistory,
    fetchConfigDiff: history.fetchConfigDiff,
    rollbackConfig: history.rollbackConfig,
    markKnownGood: history.markKnownGood,
    catalog,
    catalogLoading,
  };
}
