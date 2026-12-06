import { useCallback, useEffect, useRef } from 'react';
import type { GameProfile } from '../../types/profile';
import { envVarSignature } from '../../utils/envVarSignature';
import type { PersistEnvironment, SavedEnvironment } from './usePersistEnvironment';

interface UseLaunchEnvironmentAutosaveOptions {
  hasSavedSelectedProfile: boolean;
  profile: GameProfile;
  profileName: string;
  /** Saves only the Environment record, checked against the last persisted one. */
  persistEnvironment: PersistEnvironment;
  /**
   * The stored record whenever the editor loads, reloads or manually saves the
   * profile; each new object becomes the expected record of the next persist.
   */
  savedEnvironment?: SavedEnvironment;
}

interface LaunchEnvironmentAutosave {
  handleEnvironmentBlurAutoSave: (
    trigger: 'key' | 'value',
    row: Readonly<{ key: string; value: string }>,
    nextEnvVars: Readonly<Record<string, string>>
  ) => void;
  /** Records a write of the Environment record made elsewhere in this editor (e.g. a ProtonDB accept). */
  markEnvironmentSaved: (customEnvVars: Readonly<Record<string, string>>) => void;
}

export function useLaunchEnvironmentAutosave({
  hasSavedSelectedProfile,
  profile,
  profileName,
  persistEnvironment,
  savedEnvironment,
}: UseLaunchEnvironmentAutosaveOptions): LaunchEnvironmentAutosave {
  const environmentAutosaveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const persistEnvironmentRef = useRef(persistEnvironment);
  const latestProfileRef = useRef(profile);
  const latestProfileNameRef = useRef(profileName);
  const latestNextEnvVarsRef = useRef<Readonly<Record<string, string>>>({});
  // The env var record this hook considers already persisted for the current
  // profile: either the record the backend last reported saving, or —
  // immediately after a profile switch, before any persist has happened yet —
  // the freshly loaded profile's saved env vars. Dedupe compares against this
  // baseline, never live editor state, which already mirrors the pending edit
  // before blur fires and would suppress every persist. It is also the
  // expected record the backend checks under the profile writer lock, so a
  // concurrent change to the Environment record is reported as a conflict
  // instead of overwritten. Runtime-only.
  const lastPersistedEnvRef = useRef<Readonly<Record<string, string>> | null>(null);
  // Bumped on every profile switch so persists scheduled for the previous
  // profile neither run nor update the new profile's baseline.
  const persistRequestSeqRef = useRef(0);
  // Tail of the serialized persist queue.
  const persistChainRef = useRef<Promise<void>>(Promise.resolve());

  // Keep refs in sync with latest values
  useEffect(() => {
    persistEnvironmentRef.current = persistEnvironment;
    latestProfileRef.current = profile;
    latestProfileNameRef.current = profileName;
  }, [persistEnvironment, profile, profileName]);

  // Seed the dedupe baseline with the newly selected profile's saved env vars
  // so the first blur after a switch only persists when the edit actually
  // changes something, and so the first persist is checked against them. Also
  // invalidate any in-flight persist from the previous profile so its
  // resolution can't overwrite this seed.
  // biome-ignore lint/correctness/useExhaustiveDependencies: trigger-only dep — reseed the persisted signature when the selected profile changes
  useEffect(() => {
    lastPersistedEnvRef.current = { ...latestProfileRef.current.launch.custom_env_vars };
    persistRequestSeqRef.current += 1;
  }, [profileName]);

  // The editor learned the stored record (load, reload, manual save): check
  // the next persist against it. Declared after the profile-switch seed so
  // the stored record wins when both change together.
  useEffect(() => {
    if (savedEnvironment) {
      lastPersistedEnvRef.current = { ...savedEnvironment.customEnvVars };
    }
  }, [savedEnvironment]);

  const markEnvironmentSaved = useCallback((customEnvVars: Readonly<Record<string, string>>) => {
    lastPersistedEnvRef.current = { ...customEnvVars };
  }, []);

  // Clear timer on unmount
  useEffect(() => {
    return () => {
      if (environmentAutosaveTimerRef.current !== null) {
        clearTimeout(environmentAutosaveTimerRef.current);
        environmentAutosaveTimerRef.current = null;
      }
    };
  }, []);

  const handleEnvironmentBlurAutoSave = useCallback(
    (
      trigger: 'key' | 'value',
      row: Readonly<{ key: string; value: string }>,
      nextEnvVars: Readonly<Record<string, string>>
    ) => {
      if (!hasSavedSelectedProfile) {
        return;
      }
      if (trigger === 'value' && row.key.trim().length === 0) {
        return;
      }
      latestNextEnvVarsRef.current = { ...nextEnvVars };
      const scheduledProfileName = latestProfileNameRef.current;
      const scheduledEnvVars = { ...latestNextEnvVarsRef.current };
      const scheduledEnvSignature = envVarSignature(scheduledEnvVars);
      if (environmentAutosaveTimerRef.current !== null) {
        clearTimeout(environmentAutosaveTimerRef.current);
      }
      environmentAutosaveTimerRef.current = setTimeout(() => {
        if (latestProfileNameRef.current !== scheduledProfileName) {
          return;
        }
        const scheduledSeq = persistRequestSeqRef.current;
        // Persists run one at a time, so each is checked against the record
        // the previous one saved rather than a baseline it is about to replace.
        const persist = async () => {
          if (persistRequestSeqRef.current !== scheduledSeq) {
            return;
          }
          const expected = lastPersistedEnvRef.current;
          if (expected !== null && scheduledEnvSignature === envVarSignature(expected)) {
            return;
          }
          const result = await persistEnvironmentRef.current(scheduledProfileName, scheduledEnvVars, expected);
          // On failure or conflict leave the baseline unchanged so the next
          // blur retries against the same expected record. A persist for a
          // profile that has since been switched away from never updates it.
          if (result.ok && persistRequestSeqRef.current === scheduledSeq) {
            lastPersistedEnvRef.current = result.customEnvVars;
          }
        };
        persistChainRef.current = persistChainRef.current.then(persist, persist).catch(() => {
          // A rejected persist leaves the baseline unchanged so the next blur retries.
        });
      }, 400);
    },
    [hasSavedSelectedProfile]
  );

  return { handleEnvironmentBlurAutoSave, markEnvironmentSaved };
}
