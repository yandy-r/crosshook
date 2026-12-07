import { act, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { makeProfileDraft } from '@/test/fixtures';
import type { PrefixDepCompletePayload, PrefixVersionRepairStatus } from '@/types/prefix-deps';
import { LaunchDepGateModal } from '../launch/LaunchDepGateModal';
import { useLaunchDepGate } from '../launch/useLaunchDepGate';

const profile = makeProfileDraft({
  trainer: { required_protontricks: ['dotnet48'] },
  runtime: { prefix_path: '/mock/pfx' },
});
const profileName = 'Synthetic Quest';
const cleanStatus: PrefixVersionRepairStatus = {
  required: false,
  state: null,
  last_error: null,
  in_progress: false,
  last_recovery: null,
};

const getRepairStatus = vi.fn();
const launchGame = vi.fn();
const install = vi.fn();
let onCompletion: (event: { payload: PrefixDepCompletePayload }) => void;

vi.mock('@/context/LaunchStateContext', () => ({
  useLaunchStateContext: () => ({ launchGame, launchTrainer: vi.fn() }),
}));
vi.mock('@/hooks/useLaunchPrefixDependencyGate', () => ({
  useLaunchPrefixDependencyGate: () => ({
    getDependencyStatus: async () => [],
    getPrefixVersionRepairStatus: getRepairStatus,
    installPrefixDependency: install,
    repairPrefixWindowsVersion: vi.fn(),
    isGamescopeRunning: false,
  }),
}));
vi.mock('@/lib/events', () => ({
  subscribeEvent: async (_name: string, handler: typeof onCompletion) => {
    onCompletion = handler;
    return () => {};
  },
}));

function Gate({ selectedName = profileName }: { selectedName?: string }) {
  const depGate = useLaunchDepGate({ profile, selectedName, autoInstallPrefixDeps: true });
  return (
    <>
      <button
        type="button"
        onClick={() => void depGate.handleBeforeLaunch('game').then((allowed) => allowed && launchGame())}
      >
        Launch Game
      </button>
      <LaunchDepGateModal depGate={depGate} profile={profile} selectedName={selectedName} />
    </>
  );
}

async function startInstall() {
  const user = userEvent.setup();
  await user.click(screen.getByRole('button', { name: 'Launch Game' }));
  expect(await screen.findByText('Installing dependencies...')).toBeInTheDocument();
  expect(install).toHaveBeenCalledWith(profileName, '/mock/pfx', ['dotnet48']);
}

async function finishInstall(restoreState: 'failed' | 'pending') {
  await act(async () => {
    onCompletion({
      payload: {
        job_id: 'job-1',
        profile_name: profileName,
        prefix_path: '/mock/pfx',
        succeeded: false,
        exit_code: 0,
        install_succeeded: true,
        install_exit_code: 0,
        restore_state: restoreState,
        restore_error: 'The Windows compatibility restore did not complete.',
      },
    });
  });
}

describe('Classic launch gate after an install restore', () => {
  beforeEach(() => {
    launchGame.mockClear();
    install.mockReset().mockResolvedValue({ job_id: 'job-1' });
    getRepairStatus.mockReset().mockResolvedValueOnce(cleanStatus);
  });

  it.each(['failed', 'pending'] as const)('names the repair build after a %s restore', async (state) => {
    getRepairStatus.mockResolvedValueOnce({
      ...cleanStatus,
      required: true,
      state,
      repair_proton: { source: 'requesting_profile', build_name: 'GE-Proton11-16' },
    });
    render(<Gate />);
    await startInstall();
    await finishInstall(state);

    const dialog = await screen.findByRole('dialog', { name: 'Prefix Repair Required' });
    expect(within(dialog).getByRole('status')).toHaveTextContent(/GE-Proton11-16.*Wine may update the prefix/);
    expect(getRepairStatus).toHaveBeenNthCalledWith(2, profileName, '/mock/pfx');
    expect(launchGame).not.toHaveBeenCalled();
  });

  it.each(['missing', 'unavailable'] as const)('keeps launch blocked when repair status is %s', async (outcome) => {
    if (outcome === 'missing') getRepairStatus.mockResolvedValueOnce(cleanStatus);
    else getRepairStatus.mockRejectedValueOnce(new Error('Repair status unavailable'));
    render(<Gate />);
    await startInstall();
    await finishInstall('failed');

    const dialog = await screen.findByRole('dialog', { name: 'Prefix Repair Required' });
    expect(dialog).toHaveTextContent('The Windows compatibility restore did not complete.');
    expect(within(dialog).queryByRole('button', { name: 'Skip and Launch' })).not.toBeInTheDocument();
    expect(launchGame).not.toHaveBeenCalled();
  });

  it('ignores a restore status response after the selected profile changes', async () => {
    let resolveStatus!: (status: PrefixVersionRepairStatus) => void;
    getRepairStatus.mockReturnValueOnce(
      new Promise<PrefixVersionRepairStatus>((resolve) => {
        resolveStatus = resolve;
      })
    );
    const { rerender } = render(<Gate />);
    await startInstall();
    await finishInstall('pending');

    const dialog = screen.getByRole('dialog', { name: 'Missing Prefix Dependencies' });
    expect(dialog).toHaveAttribute('aria-busy', 'true');
    expect(within(dialog).getByRole('button', { name: 'Skip and Launch' })).toBeDisabled();
    rerender(<Gate selectedName="Other Profile" />);
    await act(async () => resolveStatus({ ...cleanStatus, required: true, state: 'pending' }));

    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(launchGame).not.toHaveBeenCalled();
  });
});
