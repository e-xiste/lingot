import type { Page } from '@playwright/test';
import { test, expect } from '../lib/fixtures';
import { cityPage, citiesUrl, corrections, correctionsAt, open, proposeOk, tid, visit } from '../lib/app';

/**
 * S1 : sortie HTML échappée. Les noms du jeu contiennent du balisage (`<b>`, `<img onerror>`, `<script>`), les
 * propositions aussi : le texte s'affiche tel quel et aucun script ne s'exécute. Pages ouvertes avec JavaScript.
 */

const NO_XSS = async (page: Page, label: string) => {
  expect(await page.evaluate(() => (window as unknown as { __xss?: unknown }).__xss), `${label} : aucun script injecté exécuté`).toBeUndefined();
  const injected = await page.evaluate(() => document.querySelectorAll('img[src="x"], script:not([src])').length);
  expect(injected, `${label} : aucun élément injecté (img src=x, script en ligne)`).toBe(0);
};

test('S1-01 Page d\'une ville : un nom à balisage s\'affiche tel quel', async ({ visitor, data }) => {
  const { page } = await visitor({ javaScript: true });
  for (const key of ['xss', 'script', 'balise', 'guillemets']) {
    const c = data.city(key);
    await open(page, cityPage(c.id));
    await expect(tid(page, 'city-name'), key).toHaveText(c.name);
    expect(await tid(page, 'city-name').evaluate((e) => e.children.length), `${key} : aucun élément dans city-name`).toBe(0);
    await NO_XSS(page, key);
  }
});

test('S1-02 Listes, pays, graphique, export et suggestions : les noms à balisage restent du texte', async ({ visitor, data }) => {
  const { page } = await visitor({ javaScript: true });
  for (const path of [citiesUrl({ country: 'FR', sort: 'name' }), citiesUrl({ q: '<' + 'img' }), citiesUrl({ q: 'window' }), '/countries/FR', '/countries', '/']) {
    await open(page, path);
    await NO_XSS(page, path);
  }
  await open(page, citiesUrl({ q: 'window' }));
  const names = await tid(page, 'city-link').allTextContents();
  expect(names.map((n) => n.trim()).sort()).toEqual([data.city('script').name, data.city('xss').name].sort());
  // Suggestions rendues par le script de la page.
  await open(page, '/about');
  await tid(page, 'goto-input').click();
  await tid(page, 'goto-input').pressSequentially('<', { delay: 60 });
  await tid(page, 'goto-input').pressSequentially('i', { delay: 60 });
  await expect(tid(page, 'goto-option').first()).toBeVisible();
  await expect(tid(page, 'goto-option').first()).toContainText('<img');
  await NO_XSS(page, 'suggestions');
});

test('S1-03 Une proposition à balisage s\'affiche telle quelle, valeur et commentaire', async ({ visitor, data }) => {
  const v = await visitor();
  const id = data.cases.propo[17];
  const value = '"><img src=x onerror="window.__xss=1">';
  const comment = '<script>window.__xss=1</script> & <b>gras</b>';
  const cid = await proposeOk(v.page, id, { value, comment });
  const js = await visitor({ javaScript: true, storageState: await v.context.storageState() });
  for (const p of [js.page]) {
    await correctionsAt(p, id);
    const row = (await corrections(p)).find((r) => r.id === cid)!;
    expect(row.text).toContain(value);
    expect(row.text).toContain(comment);
    await NO_XSS(p, 'propositions');
  }
  // Un autre navigateur voit la même chose.
  const other = await visitor({ javaScript: true });
  await correctionsAt(other.page, id);
  await NO_XSS(other.page, 'propositions, autre navigateur');
});

test('S1-04 Les paramètres de l\'adresse renvoyés dans la page sont échappés', async ({ visitor }) => {
  const { page } = await visitor({ javaScript: true });
  const q = '"><img src=x onerror=window.__xss=1>';
  await open(page, citiesUrl({ q }));
  await expect(tid(page, 'filter-q')).toHaveValue(q);
  await NO_XSS(page, 'filtre');
  for (const path of [citiesUrl({ q: '<' }), citiesUrl({ country: '"><img src=x onerror=window.__xss=1>' }), citiesUrl({ sort: '<script>window.__xss=1</script>' }),
    '/cities/%22%3E%3Cimg%20src=x%20onerror=window.__xss=1%3E', '/%3Cscript%3Ewindow.__xss=1%3C/script%3E']) {
    await visit(page, path);
    await NO_XSS(page, path);
  }
});
