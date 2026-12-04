import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { OFFLINE_UNCACHED_NOTE, OfflineReadinessPanel } from '@/components/OfflineReadinessPanel';
import type { OfflineReadinessReport } from '@/types/offline';

const report: OfflineReadinessReport = {
  profile_name: 'alpha',
  score: 100,
  readiness_state: 'ready',
  trainer_type: 'standalone',
  checks: [],
  blocking_reasons: [],
  checked_at: '2026-12-04T00:00:00Z',
};

describe('OfflineReadinessPanel', () => {
  it('notes when the report was computed without the hash cache', () => {
    render(<OfflineReadinessPanel report={{ ...report, uncached: true }} />);

    expect(screen.getByRole('note')).toHaveTextContent(OFFLINE_UNCACHED_NOTE);
  });

  it('shows no cache note for cached reports or older backends without the flag', () => {
    const { rerender } = render(<OfflineReadinessPanel report={{ ...report, uncached: false }} />);
    expect(screen.queryByText(OFFLINE_UNCACHED_NOTE)).toBeNull();

    rerender(<OfflineReadinessPanel report={report} />);
    expect(screen.queryByText(OFFLINE_UNCACHED_NOTE)).toBeNull();
  });
});
