/** State of a single prefix dependency package. */
export type DepState = 'unknown' | 'installed' | 'missing' | 'install_failed' | 'check_failed' | 'user_skipped';

/** Result of binary detection for winetricks/protontricks. */
export interface BinaryDetectionResult {
  found: boolean;
  binary_path: string | null;
  binary_name: string;
  tool_type: 'winetricks' | 'protontricks' | null;
  source: string;
}

/** Status of a single prefix dependency (from IPC). */
export interface PrefixDependencyStatus {
  package_name: string;
  state: DepState;
  checked_at: string | null;
  installed_at: string | null;
  last_error: string | null;
}

/** Persisted recovery state for a prefix Windows-version restoration. */
export type PrefixVersionRestoreState = 'pending' | 'failed';

/** Outcome of an automatic (startup or pre-install) prefix recovery. */
type PrefixRecoveryOutcome = 'restored' | 'failed';

/** Last automatic recovery of a prefix in this session. */
interface PrefixLastRecovery {
  outcome: PrefixRecoveryOutcome;
  /** Sanitized failure detail; null when restored. */
  message: string | null;
}

/** Current repair requirement for a prefix (from IPC). */
export interface PrefixVersionRepairStatus {
  required: boolean;
  state: PrefixVersionRestoreState | null;
  last_error: string | null;
  /**
   * Some job holds this prefix's lock: a dependency install, version repair or
   * startup recovery, but also an ad-hoc executable run, an update or an
   * install. On its own this does not block anything; see {@link isPrefixBusy}.
   */
  in_progress: boolean;
  last_recovery: PrefixLastRecovery | null;
  /**
   * The Proton build a repair of a winetricks row would run with (absent or
   * null without a row, for a protontricks row, or from an older backend).
   */
  repair_proton?: RepairProton | null;
  /**
   * The tool a check or install from the requesting profile runs with (the
   * backend's own selection, not raw detection). Absent or null without a
   * requesting profile, when settings could not be read, or from an older
   * backend.
   */
  dependency_tool?: DependencyToolStatus | null;
}

/** Why the tool that runs is not the one Settings or detection named. */
export type DependencyToolFallback =
  | 'settings_path_unusable'
  | 'protontricks_needs_app_id'
  | 'protontricks_prefix_mismatch';

/** The tool a check or install of this profile's prefix runs with. */
export interface DependencyToolStatus {
  /** The tool that runs; null when none can run (`message` says why). */
  tool: 'winetricks' | 'protontricks' | null;
  /** The tool path set in Settings is the one that runs. */
  from_settings: boolean;
  fallback: DependencyToolFallback | null;
  /** Fixed, path-free text: the fallback's reason, or why no tool can run. */
  message: string | null;
}

/** "Dependency tool · Winetricks" for the tool that runs (native `Snapshot::tool_caption`). */
export function dependencyToolCaption(status: PrefixVersionRepairStatus): string | null {
  switch (status.dependency_tool?.tool) {
    case 'winetricks':
      return 'Dependency tool · Winetricks';
    case 'protontricks':
      return 'Dependency tool · Protontricks';
    default:
      return null;
  }
}

/** Where a winetricks restore replay finds its Proton build, in order. */
export type RepairProtonSource = 'prefix_build' | 'install_profile' | 'requesting_profile' | 'missing';

/** The Proton build a Windows-version repair would use. */
export interface RepairProton {
  source: RepairProtonSource;
  /** The build's directory name (never a path); null when `missing`. */
  build_name: string | null;
  /**
   * The repair first sets the prefix up with this build, which upgrades the
   * prefix to it (the build that set up the prefix is gone). Absent from an
   * older backend.
   */
  sets_up_prefix?: boolean;
}

/** What {@link repairProtonNotice} adds when the repair sets the prefix up first. */
const SETUP_NOTICE = 'It first sets the prefix up with this build, which upgrades the prefix to it.';

/**
 * Text naming the Proton build a repair will use and, when the repair first
 * sets the prefix up with it, that this upgrades the prefix (native
 * `RepairProton::notice`, same texts). Null when the status names no build.
 */
export function repairProtonNotice(status: PrefixVersionRepairStatus): string | null {
  const proton = status.repair_proton;
  if (!proton) {
    return null;
  }
  const named = proton.build_name ? `, “${proton.build_name}”` : '';
  switch (proton.source) {
    case 'prefix_build':
      return `The repair uses the Proton build that set up this prefix${named}.`;
    case 'install_profile':
      if (proton.sets_up_prefix) {
        return `The Proton build that set up this prefix is no longer installed, so the repair uses the Proton build of the profile that installed the dependency${named}. ${SETUP_NOTICE}`;
      }
      return `The repair uses the Proton build of the profile that installed the dependency${named}.`;
    case 'requesting_profile':
      if (proton.sets_up_prefix) {
        return `The Proton build that set up this prefix is no longer installed, so the repair uses this profile's Proton build${named}. ${SETUP_NOTICE}`;
      }
      return `The Proton build that set up this prefix is no longer installed, so the repair uses this profile's Proton build${named}. Wine may update the prefix to this build.`;
    case 'missing':
      return 'No installed Proton build is available for this repair. Set and save a Proton version on this profile, then retry.';
  }
}

/**
 * The prefix is busy when a job holds it while a repair row exists: the row
 * is then provisional (e.g. a dependency install's pending restore) and is
 * not a repair request until the job finishes.
 */
export function isPrefixBusy(status: PrefixVersionRepairStatus): boolean {
  return status.in_progress && status.required;
}

/**
 * Outcome of the restoration phase that follows dependency installation.
 * `pending` means the restore never completed (the installer failed to spawn or
 * the job ended without a result), so the prefix still needs a repair.
 */
type PrefixVersionRestoreOutcomeState = 'not_required' | 'succeeded' | 'failed' | 'pending';

/** Payload of one `prefix-dep-log` line. */
export interface PrefixDepLogPayload {
  profile_name: string;
  prefix_path: string;
  line: string;
}

/** Returned when a prefix dependency install starts. */
export interface PrefixDepInstallStarted {
  job_id: string;
}

/** Payload emitted when dependency installation and compatibility restoration finish. */
export interface PrefixDepCompletePayload {
  job_id: string;
  profile_name: string;
  prefix_path: string;
  /** Safe overall success retained for compatibility with older consumers. */
  succeeded: boolean;
  /** Alias of install_exit_code retained for compatibility. */
  exit_code: number | null;
  install_succeeded: boolean;
  install_exit_code: number | null;
  restore_state: PrefixVersionRestoreOutcomeState;
  restore_error: string | null;
}
