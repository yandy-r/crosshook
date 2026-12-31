import { render, screen, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { MigrationScanResult } from '../../types';
import { MigrationReviewModal } from '../MigrationReviewModal';

const scanResult: MigrationScanResult = {
  suggestions: [
    {
      profile_name: 'alpha',
      field: 'steam_proton_path',
      old_path: '/steam/compatibilitytools.d/GE-Proton9-4/proton',
      new_path: '/steam/compatibilitytools.d/GE-Proton9-7/proton',
      old_proton_name: 'GE-Proton9-4',
      new_proton_name: 'GE-Proton9-7',
      confidence: 0.9,
      proton_family: 'GE-Proton',
      crosses_major_version: false,
    },
  ],
  unmatched: [],
  profiles_scanned: 1,
  affected_count: 1,
  installed_proton_versions: [],
  diagnostics: [],
};

describe('MigrationReviewModal', () => {
  it('only advertises controller buttons that gamepad navigation handles', () => {
    render(
      <MigrationReviewModal
        scanResult={scanResult}
        onClose={vi.fn()}
        onApply={vi.fn()}
        isBatchApplying={false}
        batchResult={null}
        batchError={null}
      />
    );

    const dialog = within(screen.getByRole('dialog', { name: /Fix Proton Paths/ }));
    expect(dialog.getByText('Toggle')).toBeInTheDocument();
    expect(dialog.getByText('B')).toBeInTheDocument();
    expect(dialog.queryByText('Start')).not.toBeInTheDocument();
    expect(dialog.queryByText('Confirm')).not.toBeInTheDocument();
    expect(dialog.getByRole('button', { name: 'Update 1 Profile' })).toBeEnabled();
  });
});
