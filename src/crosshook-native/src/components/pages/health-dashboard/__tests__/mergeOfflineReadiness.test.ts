import { describe, expect, it } from 'vitest';
import type { EnrichedProfileHealthReport } from '@/types';
import { mergeOfflineReadinessForRow } from '../utils';

function report(uncached?: boolean): EnrichedProfileHealthReport {
  return {
    name: 'alpha',
    status: 'healthy',
    launch_method: 'proton_run',
    issues: [],
    checked_at: '2026-12-04T00:00:00Z',
    metadata: null,
    offline_readiness: {
      profile_name: 'alpha',
      score: 90,
      readiness_state: 'ready',
      trainer_type: 'standalone',
      blocking_reasons: [],
      checked_at: '2026-12-04T00:00:00Z',
      ...(uncached === undefined ? {} : { uncached }),
    },
  };
}

describe('mergeOfflineReadinessForRow', () => {
  it('carries the brief uncached flag into the merged report', () => {
    expect(mergeOfflineReadinessForRow(report(true), undefined)?.uncached).toBe(true);
    expect(mergeOfflineReadinessForRow(report(false), undefined)?.uncached).toBe(false);
  });

  it('leaves the flag unset for briefs from older backends', () => {
    expect(mergeOfflineReadinessForRow(report(), undefined)?.uncached).toBeUndefined();
  });
});
