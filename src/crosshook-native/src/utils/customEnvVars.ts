/**
 * Pure helpers of the custom environment variables table
 * (`CustomEnvironmentVariablesSection.tsx`): the reserved-key test, the
 * per-row validation and the row ↔ record conversions.
 *
 * Ported one to one by the native view-model
 * (`crates/crosshook-view-model/src/launch/options/environment.rs`). Keep
 * the messages verbatim.
 */

/** Mirrors `RESERVED_ENV_KEYS` and `BLOCKED_ENV_KEY_PREFIXES` in crosshook-core `protondb/aggregation.rs`. */
const RESERVED_CUSTOM_ENV_KEYS = new Set([
  'WINEPREFIX',
  'STEAM_COMPAT_DATA_PATH',
  'STEAM_COMPAT_CLIENT_INSTALL_PATH',
  'LD_PRELOAD',
  'LD_LIBRARY_PATH',
  'LD_AUDIT',
  'LD_DEBUG',
  'PATH',
  'HOME',
  'SHELL',
  'NODE_OPTIONS',
  'PYTHONPATH',
]);

/** Blocked env key prefixes — mirrors `BLOCKED_ENV_KEY_PREFIXES` in crosshook-core `protondb/aggregation.rs`. */
const BLOCKED_ENV_KEY_PREFIXES = ['STEAM_COMPAT_', 'LD_'];

/**
 * A POSIX shell identifier — mirrors `is_shell_identifier` in crosshook-core
 * `platform/env.rs`. The Flatpak launch hands custom variables to the host
 * through a file `bash` sources, which cannot assign any other name.
 */
const SHELL_IDENTIFIER = /^[A-Za-z_][A-Za-z0-9_]*$/;

/** One row of the custom environment variables table. */
export type CustomEnvVarRow = { id: string; key: string; value: string };

/** Check whether an env key is reserved (exact match or prefix match). */
export function isReservedEnvKey(key: string): boolean {
  const normalized = key.trim().toUpperCase();
  return RESERVED_CUSTOM_ENV_KEYS.has(normalized) || BLOCKED_ENV_KEY_PREFIXES.some((p) => normalized.startsWith(p));
}

export function customEnvRowsToRecord(rows: CustomEnvVarRow[]): Record<string, string> {
  const out: Record<string, string> = {};
  for (const row of rows) {
    // Trimmed, so a padded key names the same variable on every launch path (YAN-1520).
    const key = row.key.trim();
    if (key.length === 0) {
      continue;
    }
    out[key] = row.value;
  }
  return out;
}

export function customEnvKeyFieldError(key: string): string | null {
  const trimmed = key.trim();
  if (trimmed.length === 0) {
    return null;
  }
  if (key.includes('=')) {
    return 'Use a non-empty key without "=" characters.';
  }
  if (key.includes('\0')) {
    return 'Key cannot contain NUL characters.';
  }
  if (!SHELL_IDENTIFIER.test(trimmed)) {
    return 'Use letters, digits and underscores, not starting with a digit.';
  }
  if (isReservedEnvKey(trimmed)) {
    return 'This key is managed by CrossHook runtime and cannot be overridden.';
  }
  return null;
}

export function customEnvDuplicateRowIds(rows: CustomEnvVarRow[]): Set<string> {
  const counts = new Map<string, number>();
  for (const row of rows) {
    const trimmed = row.key.trim();
    if (!trimmed) {
      continue;
    }
    counts.set(trimmed, (counts.get(trimmed) ?? 0) + 1);
  }
  const dup = new Set<string>();
  for (const row of rows) {
    const trimmed = row.key.trim();
    if (trimmed && (counts.get(trimmed) ?? 0) > 1) {
      dup.add(row.id);
    }
  }
  return dup;
}

export function customEnvRowError(row: CustomEnvVarRow, duplicateIds: Set<string>): string | null {
  if (duplicateIds.has(row.id)) {
    return 'This key already exists in the table.';
  }
  const keyErr = customEnvKeyFieldError(row.key);
  if (keyErr) {
    return keyErr;
  }
  if (row.value.includes('\0')) {
    return 'Value cannot contain NUL characters.';
  }
  if (row.key.trim().length === 0 && row.value.trim().length > 0) {
    return 'Enter a variable name for this row.';
  }
  return null;
}

export function customEnvRowsHaveErrors(rows: CustomEnvVarRow[]): boolean {
  const duplicateIds = customEnvDuplicateRowIds(rows);
  return rows.some((row) => customEnvRowError(row, duplicateIds) !== null);
}
