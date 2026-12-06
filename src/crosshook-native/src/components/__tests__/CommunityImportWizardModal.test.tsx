import { act, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, it, vi } from 'vitest';
import type { CommunityImportPreview } from '@/hooks/useCommunityProfiles';
import { makeCommunityImportResult, makeProfileDraft } from '@/test/fixtures';
import { mockCallCommand, renderWithMocks } from '@/test/render';
import { axe } from '@/test/setup';
import { CommunityImportWizardModal } from '../CommunityImportWizardModal';
import type { SteamAutoPopulateResult } from '../community-import/types';

vi.mock('@/lib/ipc', () => ({ callCommand: mockCallCommand }));

function makeDraft(sourcePath: string, customEnvVars: Record<string, string>): CommunityImportPreview {
  const profile = makeProfileDraft();
  profile.game.executable_path = '/example/game.exe';
  profile.launch.custom_env_vars = customEnvVars;
  const { manifest } = makeCommunityImportResult({ profile });
  return {
    profile_name: 'example-game',
    source_path: sourcePath,
    profile,
    manifest,
    required_prefix_deps: [],
  };
}

async function openFinalStep(
  sourcePath: string,
  customEnvVars: Record<string, string>,
  handlerOverrides: NonNullable<Parameters<typeof renderWithMocks>[1]>['handlerOverrides'] = {}
) {
  const user = userEvent.setup();
  const draft = makeDraft(sourcePath, customEnvVars);
  const onSave = vi.fn().mockResolvedValue(undefined);
  const onClose = vi.fn();
  const { baseElement } = renderWithMocks(
    <CommunityImportWizardModal open draft={draft} saving={false} onSave={onSave} onClose={onClose} />,
    {
      handlerOverrides: {
        auto_populate_steam: async () => {
          throw new Error('Steam unavailable in this test');
        },
        ...handlerOverrides,
      },
    }
  );
  for (let step = 0; step < 3; step += 1) {
    await user.click(await screen.findByRole('button', { name: 'Next' }));
  }
  return { user, onSave, onClose, baseElement };
}

it.each([
  '/tmp/tap/example.json',
  '/tmp/selected/example.json',
])('shows and confirms launch settings in Validate & Save for %s', async (sourcePath) => {
  const env = { EXAMPLE_SETTING: 'example value' };
  const { user, onSave, baseElement } = await openFinalStep(sourcePath, env);
  const dialog = screen.getByRole('dialog', { name: 'Community Import Wizard' });

  expect(screen.getByRole('heading', { name: 'Review launch settings' })).toBeInTheDocument();
  expect(screen.getByText('EXAMPLE_SETTING', { exact: false })).toBeInTheDocument();
  expect(screen.getByText('example value', { exact: false })).toBeInTheDocument();
  expect(onSave).not.toHaveBeenCalled();
  expect(await axe(baseElement)).toHaveNoViolations();

  const confirm = screen.getByRole('button', { name: 'Confirm & Save Profile' });
  await waitFor(() => expect(confirm).toBeEnabled());
  confirm.focus();
  await user.tab();
  expect(within(dialog).getByRole('button', { name: 'Close review dialog' })).toHaveFocus();
  await user.tab({ shift: true });
  expect(confirm).toHaveFocus();
  await user.keyboard('{Enter}');
  expect(onSave).toHaveBeenCalledExactlyOnceWith(
    'example-game',
    expect.objectContaining({ launch: expect.objectContaining({ custom_env_vars: env }) }),
    expect.anything()
  );
});

it('cancels on Escape without saving the proposed settings', async () => {
  const { user, onSave, onClose } = await openFinalStep('/tmp/selected/example.json', { EXAMPLE_SETTING: '' });
  const confirm = screen.getByRole('button', { name: 'Confirm & Save Profile' });
  confirm.focus();
  await user.keyboard('{Escape}');

  expect(onClose).toHaveBeenCalledOnce();
  expect(onSave).not.toHaveBeenCalled();
});

it('does not save if Escape closes the wizard while the final validation is running', async () => {
  const validation = Promise.withResolvers<null>();
  const validate = vi.fn(() => validation.promise);
  const { user, onSave, onClose } = await openFinalStep(
    '/tmp/selected/example.json',
    { EXAMPLE_SETTING: 'example' },
    {
      validate_launch: validate,
    }
  );
  const confirm = screen.getByRole('button', { name: 'Confirm & Save Profile' });
  await waitFor(() => expect(confirm).toBeEnabled());
  await user.click(confirm);
  expect(validate).toHaveBeenCalledOnce();
  await user.keyboard('{Escape}');
  await act(async () => validation.resolve(null));

  expect(onClose).toHaveBeenCalledOnce();
  expect(onSave).not.toHaveBeenCalled();
});

it('discards Steam discovery results from a canceled draft after opening another import', async () => {
  const firstDraft = makeDraft('/mock/tap/first.json', {});
  const secondDraft = makeDraft('/mock/tap/second.json', {});
  secondDraft.profile.game.executable_path = '/mock/games/second.exe';
  const firstDiscovery = Promise.withResolvers<SteamAutoPopulateResult>();
  const discover = vi.fn(async (args: unknown) => {
    const { request } = args as { request: { game_path: string } };
    if (request.game_path === firstDraft.profile.game.executable_path) return firstDiscovery.promise;
    throw new Error('No Steam discovery for the second profile');
  });
  const user = userEvent.setup();
  const onSave = vi.fn();
  const onClose = vi.fn();
  const wizard = (draft: CommunityImportPreview | null) => (
    <CommunityImportWizardModal open={draft !== null} draft={draft} saving={false} onSave={onSave} onClose={onClose} />
  );
  const { rerender } = renderWithMocks(wizard(firstDraft), { handlerOverrides: { auto_populate_steam: discover } });
  await user.click(screen.getByRole('button', { name: 'Next' }));
  await waitFor(() => expect(discover).toHaveBeenCalled());
  await user.click(screen.getByRole('button', { name: 'Cancel' }));
  rerender(wizard(null));
  rerender(wizard(secondDraft));
  await user.click(screen.getByRole('button', { name: 'Next' }));
  await user.click(screen.getByRole('button', { name: 'Next' }));

  const steamAppId = screen.getByRole('textbox', { name: 'Steam App ID' });
  expect(steamAppId).toHaveValue('');
  await act(async () =>
    firstDiscovery.resolve({
      app_id_state: 'Found',
      app_id: '1234',
      compatdata_state: 'NotFound',
      compatdata_path: '',
      proton_state: 'NotFound',
      proton_path: '',
      diagnostics: [],
      manual_hints: [],
    })
  );

  expect(steamAppId).toHaveValue('');
  expect(onSave).not.toHaveBeenCalled();
});

it('uses the ordinary Save action when the wizard has no additional launch settings to review', async () => {
  await openFinalStep('/tmp/selected/example.json', {});

  expect(screen.queryByRole('heading', { name: 'Review launch settings' })).not.toBeInTheDocument();
  expect(screen.getByRole('button', { name: 'Save Imported Profile' })).toBeInTheDocument();
  expect(screen.getByRole('button', { name: 'Cancel' })).toHaveFocus();
});
