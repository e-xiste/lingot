import { test, expect } from '../lib/fixtures';
import { open, pathOf, tid } from '../lib/app';
import { activeOption } from '../lib/keyboard';

/** K7 : « Aller à », motif APG Combobox (liste). JavaScript actif. */

const optionIds = (page: import('@playwright/test').Page) =>
  tid(page, 'goto-option').evaluateAll((els) => els.filter((e) => (e as HTMLElement).offsetParent !== null || e.getClientRects().length > 0).map((e) => Number(e.getAttribute('data-city-id'))));

test('K7-01 role=combobox, aria-expanded="false" au départ, aria-controls vers le listbox', async ({ visitor }) => {
  const { page } = await visitor({ javaScript: true });
  await open(page, '/');
  const input = tid(page, 'goto-input');
  await expect(input).toHaveAttribute('role', 'combobox');
  await expect(input).toHaveAttribute('aria-expanded', 'false');
  const controls = (await input.getAttribute('aria-controls')) ?? '';
  const listId = await tid(page, 'goto-listbox').getAttribute('id');
  expect(listId, 'goto-listbox a un id').toBeTruthy();
  expect(controls.split(/\s+/)).toContain(listId);
  await expect(tid(page, 'goto-listbox')).toHaveAttribute('role', 'listbox');
});

test('K7-02 Dès deux caractères, la liste propose les villes dont le nom commence par le terme', async ({ visitor, data }) => {
  const { page } = await visitor({ javaScript: true });
  await open(page, '/countries');
  const input = tid(page, 'goto-input');
  await input.click();
  await input.pressSequentially('sa', { delay: 60 });
  await expect(tid(page, 'goto-listbox')).toBeVisible();
  await expect(input).toHaveAttribute('aria-expanded', 'true');
  const want = data.suggest('sa').map((c) => c.id);
  await expect.poll(() => optionIds(page), { message: 'options dans l\'ordre des suggestions' }).toEqual(want);
  await expect(tid(page, 'goto-option').first()).toHaveAttribute('role', 'option');
  await input.pressSequentially('int-', { delay: 60 });
  await expect.poll(() => optionIds(page)).toEqual(data.suggest('saint-').map((c) => c.id));
});

test('K7-03 Flèches bas et haut parcourent les options ; Entrée ouvre la ville choisie', async ({ visitor, data }) => {
  const { page } = await visitor({ javaScript: true });
  await open(page, '/about');
  const input = tid(page, 'goto-input');
  await input.click();
  await input.pressSequentially('paris', { delay: 60 });
  const want = data.suggest('paris').map((c) => c.id);
  expect(want.length).toBe(3);
  await expect.poll(() => optionIds(page)).toEqual(want);
  await page.keyboard.press('ArrowDown');
  await expect.poll(() => activeOption(page, input), { message: 'première option active' }).toBe(String(want[0]));
  await page.keyboard.press('ArrowDown');
  await expect.poll(() => activeOption(page, input), { message: 'deuxième option active' }).toBe(String(want[1]));
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowUp');
  await expect.poll(() => activeOption(page, input), { message: 'retour à la deuxième' }).toBe(String(want[1]));
  await Promise.all([page.waitForURL((u) => u.pathname === `/cities/${want[1]}`), page.keyboard.press('Enter')]);
  expect(pathOf(page)).toBe(`/cities/${want[1]}`);
});

test('K7-04 Échap ferme la liste', async ({ visitor }) => {
  const { page } = await visitor({ javaScript: true });
  await open(page, '/');
  const input = tid(page, 'goto-input');
  await input.click();
  await input.pressSequentially('lyo', { delay: 60 });
  await expect(tid(page, 'goto-listbox')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(tid(page, 'goto-listbox')).toBeHidden();
  await expect(input).toHaveAttribute('aria-expanded', 'false');
});
