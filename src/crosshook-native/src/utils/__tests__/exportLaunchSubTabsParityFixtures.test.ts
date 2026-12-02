/**
 * Parity fixtures for the Rust launch sub-tab view-models in
 * `crates/crosshook-view-model/src/launch/options` (the sub-tab strip, the
 * offline readiness badge and the custom environment rows).
 *
 * Each case runs the real Classic TypeScript and records input and output.
 * By default this test fails when the committed JSON under
 * `crates/crosshook-view-model/tests/fixtures/ts_parity/` differs from what
 * TypeScript produces now, so a behaviour change in either copy is caught.
 * `scripts/export-ts-parity-fixtures.sh` sets `CROSSHOOK_WRITE_PARITY_FIXTURES=1`
 * to rewrite the file instead.
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { renderHook } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { LaunchSubTabId } from '@/components/launch-subtabs/types';
import { useTabVisibility } from '@/components/launch-subtabs/useTabVisibility';
import { badgeStyle } from '@/components/OfflineStatusBadge';
import { MIN_OFFLINE_READINESS_SCORE } from '@/constants/offline';
import type { LaunchMethod } from '@/types';
import {
  type CustomEnvVarRow,
  customEnvDuplicateRowIds,
  customEnvRowError,
  customEnvRowsToRecord,
} from '@/utils/customEnvVars';

const FIXTURE_FILE = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  '../../../crates/crosshook-view-model/tests/fixtures/ts_parity/launch_subtabs.json'
);
const WRITE = process.env.CROSSHOOK_WRITE_PARITY_FIXTURES === '1';
if (WRITE && process.env.CI) {
  throw new Error('CROSSHOOK_WRITE_PARITY_FIXTURES must not be set in CI: it would hide fixture drift.');
}

/** Mirrors the blur debounce literal in `hooks/profile/useLaunchEnvironmentAutosave.ts` (it has no named constant). */
const ENVIRONMENT_AUTOSAVE_DELAY_MS = 400;

const LAUNCH_METHODS: LaunchMethod[] = ['native', 'proton_run', 'steam_applaunch'];
const BADGE_SCORES: (number | null)[] = [null, 0, 50, 59, 60, 79, 80, 100];
const BADGE_STATES: (string | null)[] = [null, 'unconfigured', 'ready', 'blocked_missing_trainer'];

interface BadgeCase {
  score: number | null;
  state: string | null;
  loading: boolean;
  label: string;
  compact: string;
  a11y: string;
}

interface EnvRowCase {
  name: string;
  rows: [string, string][];
  errors: (string | null)[];
  record: Record<string, string>;
}

function visibleTabs(method: LaunchMethod): LaunchSubTabId[] {
  // `useTabVisibility` is a hook by name only; `renderHook` keeps the rules-of-hooks lint honest.
  const { result, unmount } = renderHook(() => useTabVisibility(method));
  const tabs = result.current.tabs;
  unmount();
  return tabs;
}

function badgeCase(score: number | null, state: string | null, loading: boolean): BadgeCase {
  const full = badgeStyle(score, state, loading, false);
  const compact = badgeStyle(score, state, loading, true);
  return { score, state, loading, label: full.label, compact: compact.label, a11y: full.aria };
}

/** Runs the component's per-row validation the way `CustomEnvironmentVariablesSection` renders it. */
function envRowCase(name: string, rows: [string, string][]): EnvRowCase {
  const typed: CustomEnvVarRow[] = rows.map(([key, value], index) => ({ id: `row-${index}`, key, value }));
  const duplicateIds = customEnvDuplicateRowIds(typed);
  return {
    name,
    rows,
    errors: typed.map((row) => customEnvRowError(row, duplicateIds)),
    record: customEnvRowsToRecord(typed),
  };
}

const ENV_ROW_CASES: EnvRowCase[] = [
  envRowCase('blank_draft_row', [['', '']]),
  envRowCase('blank_key_with_whitespace_value', [['  ', '   ']]),
  envRowCase('value_without_a_name', [['', '1']]),
  envRowCase('equals_in_key', [['A=B', '1']]),
  envRowCase('nul_in_key', [['A\0B', '1']]),
  envRowCase('nul_in_value', [['FOO', '1\0']]),
  envRowCase('duplicate_keys', [
    ['FOO', '1'],
    ['FOO', '2'],
  ]),
  envRowCase('duplicate_keys_trimmed_keep_untrimmed_record_keys', [
    ['FOO', '1'],
    [' FOO ', '2'],
  ]),
  envRowCase('duplicate_wins_over_other_errors', [
    ['A=B', '1'],
    ['A=B', '2'],
  ]),
  envRowCase('reserved_path_mixed_case', [['path', '/usr/bin']]),
  envRowCase('reserved_padded_mixed_case', [['  StEaM_ComPat_Data_Path  ', '/pfx']]),
  envRowCase('reserved_steam_compat_appid', [['STEAM_COMPAT_APPID', '1245620']]),
  envRowCase('reserved_ld_prefix', [['LD_SOMETHING', '1']]),
  envRowCase('near_misses', [
    ['LD', '1'],
    ['STEAM_COMPAT', '1'],
    ['dxvk_hud', 'full'],
    ['PATH_SUFFIX', '/x'],
  ]),
  envRowCase('record_drops_blank_keys_and_duplicate_overwrites', [
    ['', 'ignored'],
    ['KEY', 'first'],
    ['KEY', 'second'],
    ['  ', 'x'],
  ]),
  envRowCase('valid_rows', [
    ['DXVK_HUD', 'full'],
    ['MANGOHUD', '1'],
    ['__GL_SHADER_DISK_CACHE', '0'],
  ]),
];

describe('TS parity fixtures for crosshook-view-model launch sub-tabs', () => {
  it('matches Classic tab visibility, offline badge, custom environment rows and constants', () => {
    const badges = BADGE_SCORES.flatMap((score) =>
      BADGE_STATES.flatMap((state) => [false, true].map((loading) => badgeCase(score, state, loading)))
    );
    const text = `${JSON.stringify(
      {
        tabs: LAUNCH_METHODS.map((method) => ({ method, tabs: visibleTabs(method) })),
        badges,
        env_rows: ENV_ROW_CASES,
        constants: {
          environment_debounce_ms: ENVIRONMENT_AUTOSAVE_DELAY_MS,
          min_offline_readiness_score: MIN_OFFLINE_READINESS_SCORE,
        },
      },
      null,
      2
    )}\n`;
    if (WRITE) {
      mkdirSync(path.dirname(FIXTURE_FILE), { recursive: true });
      writeFileSync(FIXTURE_FILE, text);
      return;
    }
    expect(JSON.parse(readFileSync(FIXTURE_FILE, 'utf8'))).toEqual(JSON.parse(text));
  });
});
