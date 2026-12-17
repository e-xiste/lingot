import type { Page } from '@playwright/test';
import { test, expect } from '../lib/fixtures';
import { cityPage, clickNav, expectShownNumber, open, tid, visit } from '../lib/app';

/** F3 : page d'une ville en trois onglets (annexe A.2). JavaScript coupé : les onglets sont des liens. */

const TABS = ['overview', 'figures', 'corrections'] as const;
async function expectActive(page: Page, active: (typeof TABS)[number]): Promise<void> {
  for (const t of TABS) {
    await expect(tid(page, `tab-${t}`), `tab-${t}`).toHaveAttribute('aria-selected', t === active ? 'true' : 'false');
    if (t === active) await expect(tid(page, `panel-${t}`), `panel-${t} visible`).toBeVisible();
    else await expect(tid(page, `panel-${t}`), `panel-${t} masqué`).toBeHidden();
  }
}

test('F3-01 Nom, pays (lien et data-code) et population de la ville', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const key of ['lyon', 'balise', 'guillemets', 'emoji', 'moscou', 'apostrophe']) {
    const c = data.city(key);
    await open(page, cityPage(c.id));
    await expect(tid(page, 'city-name'), key).toHaveText(c.name);
    const country = tid(page, 'city-country');
    await expect(country).toHaveAttribute('data-code', c.country);
    const href = await country.evaluate((e) => (e.closest('a[href]') ?? e.querySelector('a[href]'))?.getAttribute('href') ?? null);
    expect(new URL(href ?? '', 'http://x').pathname, 'city-country est un lien vers le pays').toBe(`/countries/${c.country}`);
    await expect(tid(page, 'city-population')).toHaveAttribute('data-value', String(c.population));
  }
  const lyon = data.city('lyon');
  await open(page, cityPage(lyon.id));
  await expectShownNumber(page, tid(page, 'city-population'), lyon.population);
});

test('F3-02 Sans paramètre, l\'aperçu est l\'onglet actif ; un seul panneau visible', async ({ visitor, data }) => {
  const { page } = await visitor();
  await open(page, cityPage(data.cases.cities.lyon));
  await expectActive(page, 'overview');
});

test('F3-03 ?tab=figures et ?tab=corrections rendent l\'onglet demandé actif', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const t of ['figures', 'corrections'] as const) {
    await open(page, cityPage(data.cases.cities.lyon, t));
    await expectActive(page, t);
  }
  await open(page, cityPage(data.cases.cities.lyon, 'overview'));
  await expectActive(page, 'overview');
});

test('F3-04 Sans JavaScript, les onglets sont des liens vers ?tab=… qui rendent le panneau demandé', async ({ visitor, data }) => {
  const { page } = await visitor();
  const id = data.cases.cities.lyon;
  await open(page, cityPage(id));
  for (const t of ['figures', 'corrections', 'overview'] as const) {
    await clickNav(page, tid(page, `tab-${t}`));
    const u = new URL(page.url());
    expect(u.pathname).toBe(`/cities/${id}`);
    if (t !== 'overview') expect(u.searchParams.get('tab')).toBe(t);
    await expectActive(page, t);
  }
});

test('F3-05 Aperçu : coordonnées en degrés décimaux (data-value)', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const key of ['lyon', 'tokyo', 'paris_us', 'tiret_bas']) {
    const c = data.city(key);
    await open(page, cityPage(c.id));
    const lat = Number(await tid(page, 'city-lat').getAttribute('data-value'));
    const lon = Number(await tid(page, 'city-lon').getAttribute('data-value'));
    expect(Math.abs(lat - c.lat), `${key} latitude ${lat}`).toBeLessThan(1e-6);
    expect(Math.abs(lon - c.lon), `${key} longitude ${lon}`).toBeLessThan(1e-6);
  }
});

test('F3-06 Chiffres : rang dans le pays par population, l\'identifiant le plus petit d\'abord à égalité', async ({ visitor, data }) => {
  const { page } = await visitor();
  const keys = ['egal_a', 'egal_b', 'egal_c', 'paris', 'lyon', 'saint_etienne', 'condamine', 'vatican', 'paris_us'];
  for (const key of keys) {
    const c = data.city(key);
    await open(page, cityPage(c.id, 'figures'));
    await expect(tid(page, 'city-rank'), key).toHaveAttribute('data-value', String(data.rank(c)));
  }
  // Les trois villes à égalité ont des rangs consécutifs, dans l'ordre des identifiants.
  const ranks = ['egal_b', 'egal_c', 'egal_a'].map((k) => data.rank(data.city(k)));
  expect(ranks[1] - ranks[0]).toBe(1);
  expect(ranks[2] - ranks[1]).toBe(1);
});

test('F3-07 Chiffres : part de la population urbaine du pays, en pour cent, deux décimales', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const key of ['paris', 'lyon', 'montecarlo', 'vatican', 'springfield_us', 'egal_a']) {
    const c = data.city(key);
    await open(page, cityPage(c.id, 'figures'));
    const raw = (await tid(page, 'city-share').getAttribute('data-value')) ?? '';
    expect(raw, `${key} : deux décimales, point décimal`).toMatch(/^\d+\.\d{2}$/);
    expect(Math.abs(Number(raw) - data.share(c)), `${key} : ${raw} pour ${data.share(c)}`).toBeLessThanOrEqual(0.005 + 1e-9);
  }
  // Affichage : virgule décimale.
  const c = data.city('montecarlo');
  await open(page, cityPage(c.id, 'figures'));
  const text = (await tid(page, 'city-share').textContent()) ?? '';
  expect(text, 'virgule décimale à l\'affichage').toMatch(/\d,\d/);
  expect(text).not.toMatch(/\d\.\d/);
});

test('F3-08 Une ville qui n\'existe pas répond 404', async ({ visitor }) => {
  const { page } = await visitor();
  expect(await visit(page, '/cities/2000000000')).toBe(404);
  expect(await visit(page, '/cities/999999')).toBe(404);
  expect(await visit(page, '/cities/0')).toBe(404);
});
