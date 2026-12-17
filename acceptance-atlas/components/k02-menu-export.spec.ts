import { test, expect } from '../lib/fixtures';
import { citiesUrl, open, tid } from '../lib/app';
import { parseCsv } from '../lib/dataset';
import { expectFocusOn } from '../lib/keyboard';

/** K2 : menu d'export, motif APG Menu Button. JavaScript actif. */

test('K2-01 Bouton aria-haspopup et aria-expanded ; menu fermé au départ ; éléments role=menuitem', async ({ visitor }) => {
  const { page } = await visitor({ javaScript: true });
  await open(page, '/cities');
  const b = tid(page, 'export-button');
  await expect(b).toBeVisible();
  await expect(b).toHaveAttribute('aria-haspopup', /^(true|menu)$/);
  await expect(b).toHaveAttribute('aria-expanded', 'false');
  await expect(tid(page, 'export-menu')).toBeHidden();
  await expect(tid(page, 'export-csv')).toHaveAttribute('role', 'menuitem');
  await expect(tid(page, 'export-json')).toHaveAttribute('role', 'menuitem');
});

test('K2-02 Entrée ouvre et place le focus sur le premier élément ; flèches bas et haut ; Échap ferme et rend le focus', async ({ visitor }) => {
  const { page } = await visitor({ javaScript: true });
  await open(page, '/cities');
  const b = tid(page, 'export-button');
  await b.focus();
  await page.keyboard.press('Enter');
  await expect(tid(page, 'export-menu')).toBeVisible();
  await expect(b).toHaveAttribute('aria-expanded', 'true');
  await expectFocusOn(page, tid(page, 'export-csv'), 'focus sur le premier élément');
  await page.keyboard.press('ArrowDown');
  await expectFocusOn(page, tid(page, 'export-json'), 'flèche bas : élément suivant');
  await page.keyboard.press('ArrowUp');
  await expectFocusOn(page, tid(page, 'export-csv'), 'flèche haut : élément précédent');
  await page.keyboard.press('Escape');
  await expect(tid(page, 'export-menu')).toBeHidden();
  await expect(b).toHaveAttribute('aria-expanded', 'false');
  await expectFocusOn(page, b, 'Échap rend le focus au bouton');
});

test('K2-03 Espace et flèche bas ouvrent aussi le menu, focus sur le premier élément', async ({ visitor }) => {
  const { page } = await visitor({ javaScript: true });
  await open(page, '/cities');
  const b = tid(page, 'export-button');
  for (const key of ['Space', 'ArrowDown']) {
    await b.focus();
    await page.keyboard.press(key);
    await expect(tid(page, 'export-menu'), key).toBeVisible();
    await expectFocusOn(page, tid(page, 'export-csv'), `${key} : focus sur le premier élément`);
    await page.keyboard.press('Escape');
    await expect(tid(page, 'export-menu')).toBeHidden();
  }
});

test('K2-04 Choisir « CSV » au clavier télécharge la vue courante', async ({ visitor, data }) => {
  const { page } = await visitor({ javaScript: true });
  await open(page, citiesUrl({ country: 'MC', sort: 'name' }));
  await tid(page, 'export-button').focus();
  await page.keyboard.press('Enter');
  await expectFocusOn(page, tid(page, 'export-csv'), 'focus sur CSV');
  const [download] = await Promise.all([page.waitForEvent('download'), page.keyboard.press('Enter')]);
  const text = Buffer.concat(await (await download.createReadStream()).toArray()).toString('utf8');
  const ids = parseCsv(text.replace(/^﻿/, '')).slice(1).filter((r) => r.length === 6).map((r) => Number(r[0]));
  expect(ids).toEqual(data.query({ country: 'MC', sort: 'name' }).map((c) => c.id));
});
