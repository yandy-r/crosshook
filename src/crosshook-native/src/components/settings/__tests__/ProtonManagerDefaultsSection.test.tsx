import { render, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { DEFAULT_APP_SETTINGS } from '@/types/settings';
import { ProtonManagerDefaultsSection } from '../ProtonManagerDefaultsSection';

// The backend lists only its trusted install roots and ignores any Steam path,
// so the section sends no arguments.
const callCommandMock = vi.fn();
vi.mock('@/lib/ipc', () => ({
  callCommand: (name: string, args?: unknown) => callCommandMock(name, args),
}));

describe('ProtonManagerDefaultsSection IPC contract', () => {
  beforeEach(() => {
    callCommandMock.mockReset();
    callCommandMock.mockResolvedValue([]);
  });

  it('resolves install roots without a Steam path', async () => {
    render(
      <ProtonManagerDefaultsSection
        settings={DEFAULT_APP_SETTINGS}
        onPersistSettings={vi.fn().mockResolvedValue(undefined)}
      />
    );

    await waitFor(() => expect(callCommandMock).toHaveBeenCalledWith('protonup_resolve_install_roots', undefined));
  });
});
