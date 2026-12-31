import { expect, test } from '@playwright/test';
import type { GameProfile } from '../src/types/profile';
import { attachConsoleCapture } from './helpers';
import { openHeroDetailTab, waitForCrosshookDevIpc } from './navigation-helpers';

test('Classic shows the Proton repair notice after a failed dependency restore', async ({ page }) => {
  const capture = attachConsoleCapture(page);
  await page.goto('/?prefixRestore=failed');
  await waitForCrosshookDevIpc(page);
  await page.evaluate(async () => {
    const ipc = window.__CROSSHOOK_DEV__;
    const name = 'Test Game Alpha';
    const profile = (await ipc?.callCommand('profile_load', { name })) as GameProfile | undefined;
    if (!profile) throw new Error('Missing the launch repair demo profile');
    await ipc?.callCommand('profile_save', {
      name,
      data: {
        ...profile,
        game: { ...profile.game, executable_path: '/mock/launch-repair/game.exe' },
        runtime: {
          ...profile.runtime,
          prefix_path: '/mock/launch-repair/pfx',
          proton_path: '/mock/compatibilitytools.d/Synthetic Proton',
        },
        trainer: { ...profile.trainer, required_protontricks: ['dotnet48'] },
      },
    });
  });

  await openHeroDetailTab(page, 'Launch options');
  const launch = page.getByRole('button', { name: 'Launch Game', exact: true });
  await expect(launch).toBeEnabled();
  await launch.click();
  const install = page.getByRole('dialog', { name: 'Missing Prefix Dependencies' });
  await install.getByRole('button', { name: 'Install + Launch' }).click();

  const repair = page.getByRole('dialog', { name: 'Prefix Repair Required' });
  await expect(repair.getByRole('status')).toHaveText(/Synthetic Proton.*upgrades the prefix/);
  await expect(repair.getByRole('button', { name: 'Skip and Launch' })).toHaveCount(0);
  await repair.getByRole('button', { name: 'Repair + Launch' }).press('Enter');
  await expect(repair).toHaveCount(0);
  await expect(page.getByText(/^[1-9][0-9]* lines?$/)).toBeVisible();
  expect(capture.errors).toEqual([]);
});
