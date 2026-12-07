import type {
  BinaryDetectionResult,
  PrefixDepCompletePayload,
  PrefixDependencyStatus,
  PrefixDepInstallStarted,
  PrefixVersionRepairStatus,
} from '../../../types/prefix-deps';
import { emitMockEvent } from '../eventBus';
import type { Handler } from './types';

let nextPrefixDepJob = 0;

const MOCK_BINARY_DETECTION: BinaryDetectionResult = {
  found: true,
  binary_path: '/usr/bin/winetricks',
  binary_name: 'winetricks',
  tool_type: 'winetricks',
  source: 'PATH',
};

const MOCK_PREFIX_VERSION_REPAIR_STATUS: PrefixVersionRepairStatus = {
  required: false,
  state: null,
  last_error: null,
  in_progress: false,
  last_recovery: null,
  dependency_tool: { tool: 'winetricks', from_settings: false, fallback: null, message: null },
};

const MOCK_RESTORE_ERROR = 'The Windows compatibility restore did not complete.';
const prefixRestores = new Map<string, { installed: PrefixDependencyStatus[]; repairRequired: boolean }>();

function installedPackages(packages: string[]): PrefixDependencyStatus[] {
  const now = new Date().toISOString();
  return packages.map((package_name) => ({
    package_name,
    state: 'installed',
    checked_at: now,
    installed_at: now,
    last_error: null,
  }));
}

const PREFIX_DEP_LINE_INTERVAL_MS = 300;
const pendingPrefixDepTimers = new Set<number>();

function schedulePrefixDepTimeout(callback: () => void, delayMs: number): void {
  const id = window.setTimeout(() => {
    pendingPrefixDepTimers.delete(id);
    callback();
  }, delayMs);
  pendingPrefixDepTimers.add(id);
}

export function registerPrefixDeps(map: Map<string, Handler>): void {
  // Opt in to a successful install followed by a failed Windows-version restore.
  const failRestore = new URLSearchParams(window.location.search).get('prefixRestore') === 'failed';

  map.set('detect_protontricks_binary', async (): Promise<BinaryDetectionResult> => {
    return structuredClone(MOCK_BINARY_DETECTION);
  });

  map.set('check_prefix_dependencies', async (args): Promise<PrefixDependencyStatus[]> => {
    const { packages } = args as { packages: string[] };
    return installedPackages(packages ?? []);
  });

  map.set('install_prefix_dependency', async (args): Promise<PrefixDepInstallStarted> => {
    const jobId = `mock-prefix-deps-${++nextPrefixDepJob}`;
    const { profileName, prefixPath, packages } = args as {
      profileName: string;
      prefixPath: string;
      packages: string[];
    };
    const lines = (packages ?? []).flatMap((pkg) => [
      `[dev-mock] Executing winetricks ${pkg}`,
      `[dev-mock] ${pkg} installed`,
    ]);
    lines.forEach((line, index) => {
      schedulePrefixDepTimeout(
        () => {
          emitMockEvent('prefix-dep-log', { profile_name: profileName, prefix_path: prefixPath, line });
        },
        PREFIX_DEP_LINE_INTERVAL_MS * (index + 1)
      );
    });
    schedulePrefixDepTimeout(
      () => {
        if (failRestore) {
          const existing = prefixRestores.get(prefixPath)?.installed ?? [];
          const names = new Set([...existing.map(({ package_name }) => package_name), ...(packages ?? [])]);
          prefixRestores.set(prefixPath, { installed: installedPackages([...names]), repairRequired: true });
        }
        const payload: PrefixDepCompletePayload = {
          job_id: jobId,
          profile_name: profileName,
          prefix_path: prefixPath,
          succeeded: !failRestore,
          exit_code: 0,
          install_succeeded: true,
          install_exit_code: 0,
          restore_state: failRestore ? 'failed' : 'not_required',
          restore_error: failRestore ? MOCK_RESTORE_ERROR : null,
        };
        emitMockEvent('prefix-dep-complete', payload);
      },
      PREFIX_DEP_LINE_INTERVAL_MS * (lines.length + 1)
    );
    return { job_id: jobId };
  });

  map.set('get_dependency_status', async (args): Promise<PrefixDependencyStatus[]> => {
    const { prefixPath } = args as { prefixPath: string };
    return structuredClone(prefixRestores.get(prefixPath)?.installed ?? []);
  });

  map.set('get_prefix_version_repair_status', async (args): Promise<PrefixVersionRepairStatus> => {
    const { prefixPath } = args as { prefixPath: string };
    const status = structuredClone(MOCK_PREFIX_VERSION_REPAIR_STATUS);
    if (prefixRestores.get(prefixPath)?.repairRequired) {
      status.required = true;
      status.state = 'failed';
      status.last_error = MOCK_RESTORE_ERROR;
      status.repair_proton = { source: 'requesting_profile', build_name: 'Synthetic Proton', sets_up_prefix: true };
    }
    return status;
  });

  map.set('repair_prefix_windows_version', async (args): Promise<PrefixVersionRepairStatus> => {
    const { prefixPath } = args as { prefixPath: string };
    const restore = prefixRestores.get(prefixPath);
    if (restore) restore.repairRequired = false;
    return structuredClone(MOCK_PREFIX_VERSION_REPAIR_STATUS);
  });
}

export function resetPrefixDepsMockState(): void {
  prefixRestores.clear();
  for (const timerId of pendingPrefixDepTimers) {
    window.clearTimeout(timerId);
  }
  pendingPrefixDepTimers.clear();
}
