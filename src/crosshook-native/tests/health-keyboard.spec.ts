import { expect, test } from '@playwright/test';

test('Tab reaches the Health sort headers and rows, and Enter works on both', async ({ page }) => {
  await page.goto('/?fixture=populated');
  await page.getByRole('tab', { name: 'Health', exact: true }).click();
  const table = page.getByRole('table', { name: 'Profile health status', exact: true });
  await expect(table).toBeVisible();

  await page.getByRole('button', { name: 'Check version status for all displayed profiles' }).focus();
  await page.keyboard.press('Tab');
  await expect(table.getByRole('button', { name: 'Status' })).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(table.getByRole('button', { name: 'Name' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(table.getByRole('columnheader', { name: 'Name' })).toHaveAttribute('aria-sort', 'ascending');

  // The other seven headers, then the first row.
  for (let i = 0; i < 8; i += 1) await page.keyboard.press('Tab');
  const firstRow = table.locator('tr.crosshook-health-dashboard-row').first();
  await expect(firstRow).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(firstRow).toHaveAttribute('aria-expanded', 'true');
});
