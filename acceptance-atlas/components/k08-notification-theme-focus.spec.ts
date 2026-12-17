import { test, expect } from '../lib/fixtures';
import { annexPages, chooseTheme, cityPage, correctionsAt, fillCorrection, open, tid } from '../lib/app';
import { focusWithoutIndicator } from '../lib/keyboard';
import type { Dataset } from '../lib/dataset';

/** K8 : notification (Status) ; K9 : thème avec JavaScript ; K10 : indicateur de focus visible. JavaScript actif. */

const cityFor = (data: Dataset, n: number) => data.cases.propo[(30 + n) % data.cases.propo.length];

test('K8-01 Après une proposition, la notification paraît dans une zone role=status, et toast-close la ferme', async ({ visitor, data }) => {
  const { page } = await visitor({ javaScript: true });
  const id = cityFor(data, 1);
  const before = (await correctionsAt(page, id)).length;
  await fillCorrection(page, { field: 'population', value: '777' });
  await tid(page, 'correction-submit').click();
  const toast = tid(page, 'toast');
  await expect(toast).toBeVisible({ timeout: 10_000 });
  const live = await toast.evaluate((e) => !!e.closest('[role="status"], [aria-live="polite"]'));
  expect(live, 'zone role=status ou aria-live=polite').toBe(true);
  await expect(tid(page, 'correction-row')).toHaveCount(before + 1);
  await tid(page, 'toast-close').click();
  await expect(toast).toBeHidden();
});

test('K9-01 Avec JavaScript, le thème choisi s\'applique et reste après rechargement', async ({ visitor }) => {
  const { page } = await visitor({ javaScript: true });
  await open(page, '/cities?sort=name');
  await chooseTheme(page, 'dark');
  await page.reload();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await chooseTheme(page, 'light');
  await open(page, '/about');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
});

test('K10-01 Indicateur de focus visible sur chaque élément atteint au clavier, thème clair', async ({ visitor, data }) => {
  const { page } = await visitor({ javaScript: true });
  for (const p of [...annexPages(data), { label: 'propositions', path: cityPage(data.cases.cities.lyon, 'corrections') }]) {
    await open(page, p.path);
    expect(await focusWithoutIndicator(page), `${p.label} : éléments sans indicateur de focus`).toEqual([]);
  }
});

test('K10-02 Indicateur de focus visible sur chaque élément atteint au clavier, thème sombre', async ({ visitor, data }) => {
  const { page } = await visitor({ javaScript: true });
  await open(page, '/');
  await chooseTheme(page, 'dark');
  for (const p of annexPages(data)) {
    await open(page, p.path);
    expect(await focusWithoutIndicator(page), `${p.label} : éléments sans indicateur de focus`).toEqual([]);
  }
});
