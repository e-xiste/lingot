import type { Page } from '@playwright/test';
import { test, expect } from '../lib/fixtures';
import { citiesUrl, clickNav, expectNoFormError, expectRefusedList, open, resultCount, rowIds, submit, setField, tid, visit } from '../lib/app';
import { frenchInt } from '../lib/env';
import type { Dataset, Query } from '../lib/dataset';

/** F2 : tableau des villes (3.1, 3.2, annexe A.1). JavaScript coupé : chaque vue est une URL. */

async function expectView(page: Page, data: Dataset, query: Query, pageNo = 1, size = 25): Promise<void> {
  const all = data.query(query);
  expect(await resultCount(page), 'nombre exact de résultats').toBe(all.length);
  expect(await rowIds(page), `lignes de la page ${pageNo}`).toEqual(all.slice((pageNo - 1) * size, pageNo * size).map((c) => c.id));
}
const sortState = (page: Page, id: string) =>
  tid(page, id).evaluate((el) => (el.closest('[aria-sort]') ?? el).getAttribute('aria-sort') ?? 'none');

test('F2-01 Vue par défaut : population décroissante, 25 lignes, page 1, nombre exact de résultats', async ({ visitor, data }) => {
  const { page } = await visitor();
  await open(page, '/cities');
  await expectView(page, data, {});
  await expect(tid(page, 'page-current')).toHaveAttribute('data-page', '1');
  await expect(tid(page, 'page-prev'), 'pas de page précédente sur la page 1').toHaveCount(0);
  await expect(tid(page, 'page-next')).toHaveCount(1);
  await expectNoFormError(page);
});

test('F2-02 Chaque ligne porte data-city-id, data-population (brute), data-country et un lien vers sa ville', async ({ visitor, data }) => {
  const { page } = await visitor();
  await open(page, citiesUrl({ sort: 'name', size: 100 }));
  const rows = await tid(page, 'city-row').evaluateAll((els) => els.map((e) => ({
    id: Number(e.getAttribute('data-city-id')),
    population: e.getAttribute('data-population'),
    country: e.getAttribute('data-country'),
    links: Array.from(e.querySelectorAll('[data-testid="city-link"]')).map((a) => ({ href: a.getAttribute('href'), text: a.textContent ?? '' })),
  })));
  expect(rows.length).toBe(100);
  for (const r of rows) {
    const c = data.city(r.id);
    expect(r.population, `ville ${r.id}`).toBe(String(c.population));
    expect(r.country, `ville ${r.id}`).toBe(c.country);
    expect(r.links.length, `un lien city-link dans la ligne ${r.id}`).toBe(1);
    expect(new URL(r.links[0].href ?? '', 'http://x').pathname).toBe(`/cities/${r.id}`);
    expect(r.links[0].text.trim(), 'le lien porte le nom, tel quel').toBe(c.name);
  }
});

test('F2-03 Nombres en français : nombre de résultats et populations avec séparateur de milliers insécable', async ({ visitor, data }) => {
  const { page } = await visitor();
  await open(page, '/cities');
  expect(await tid(page, 'result-count').textContent(), 'result-count').toMatch(frenchInt(data.cases.total));
  const first = data.query({})[0];
  expect(await tid(page, 'city-row').first().textContent(), 'population de la première ligne').toMatch(frenchInt(first.population));
});

test('F2-04 Filtre q : le nom, en minuscules, contient q en minuscules', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const q of ['bourg', 'BOURG', 'BoUrG', 'paris', 'МОСК', 'ＺÉ']) {
    await open(page, citiesUrl({ q, size: 100 }));
    await expectView(page, data, { q }, 1, 100);
    expect(data.query({ q }).length, `le jeu a des villes pour ${q}`).toBeGreaterThan(0);
  }
});

test('F2-05 Filtre q : les accents comptent (é n\'est pas e)', async ({ visitor, data }) => {
  const { page } = await visitor();
  await open(page, citiesUrl({ q: 'étam' }));
  expect(await rowIds(page)).toEqual([data.cases.cities.etampes_acc]);
  await open(page, citiesUrl({ q: 'ÉTAM' }));
  expect(await rowIds(page)).toEqual([data.cases.cities.etampes_acc]);
  await open(page, citiesUrl({ q: 'etam' }));
  expect(await rowIds(page)).toEqual([data.cases.cities.etampes]);
});

test('F2-06 Filtre q : _ et % sont des caractères comme les autres', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const [q, key] of [['e_h', 'souligne'], ['0%', 'pourcent'], ['"petit"', 'guillemets'], ['<b>', 'balise'], [', la', 'virgule']] as const) {
    await open(page, citiesUrl({ q }));
    expect(await rowIds(page), `q=${q}`).toEqual([data.cases.cities[key]]);
    expect(await resultCount(page)).toBe(1);
  }
});

test('F2-07 Filtre q : retrait des blancs de début et de fin', async ({ visitor, data }) => {
  const { page } = await visitor();
  await open(page, citiesUrl({ q: '  \tbourg \n' }));
  await expectView(page, data, { q: 'bourg' });
  await open(page, citiesUrl({ q: '   ' }));
  await expectView(page, data, {});
});

test('F2-08 Filtre q : 2 à 50 caractères (points de code) ; 1 ou plus de 50 : form-error et aucune ligne', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const q of ['a', ' é ', 'x'.repeat(51), '🏙']) {
    await visit(page, citiesUrl({ q }));
    await expectRefusedList(page);
  }
  // Deux points de code hors du plan de base (quatre unités UTF-16) : valide.
  await open(page, citiesUrl({ q: '🏙🏙' }));
  expect(await rowIds(page)).toEqual([data.cases.cities.emoji]);
  // 26 points de code mais 52 unités UTF-16 : valide.
  await open(page, citiesUrl({ q: '🏙'.repeat(26) }));
  await expectNoFormError(page);
  expect(await resultCount(page)).toBe(0);
  await open(page, citiesUrl({ q: 'x'.repeat(50) }));
  await expectNoFormError(page);
  expect(await resultCount(page)).toBe(0);
});

test('F2-09 Filtre country : les villes du pays ; code inconnu : form-error et aucune ligne', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const country of [data.cases.big, 'MC', 'US']) {
    await open(page, citiesUrl({ country, size: 100 }));
    await expectView(page, data, { country }, 1, 100);
  }
  await open(page, citiesUrl({ country: 'AQ' }));
  expect(await resultCount(page)).toBe(0);
  await expect(tid(page, 'city-row')).toHaveCount(0);
  for (const country of ['QQ', 'FRA', 'F']) {
    await visit(page, citiesUrl({ country }));
    await expectRefusedList(page);
  }
});

test('F2-10 Filtres combinés : nom et pays', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const [q, country] of [['paris', 'US'], ['saint', 'FR'], ['bourg', data.cases.big], ['ville', 'FR']]) {
    await open(page, citiesUrl({ q, country, size: 50 }));
    await expectView(page, data, { q, country }, 1, 50);
  }
});

test('F2-11 Sélecteur de pays : « Tous » puis les pays par ordre alphabétique, valeur = code', async ({ visitor, data }) => {
  const { page } = await visitor();
  await open(page, '/cities');
  const opts = await tid(page, 'filter-country').locator('option').evaluateAll((els) => els.map((o) => ({ v: (o as HTMLOptionElement).value, t: (o.textContent ?? '').trim() })));
  expect(opts[0].t, 'première option').toBe('Tous');
  expect(opts.slice(1).map((o) => o.v)).toEqual(data.countriesByName().map((c) => c.code));
  const sizes = await tid(page, 'filter-size').locator('option').evaluateAll((els) => els.map((o) => (o as HTMLOptionElement).value));
  expect(sizes).toEqual(['25', '50', '100']);
});

test('F2-12 Tri par nom, croissant et décroissant : ordre des points de code, puis identifiant croissant', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const sort of ['name', '-name'] as const) {
    for (const pageNo of [1, 2, 60, 120]) {
      await open(page, citiesUrl({ sort, page: pageNo }));
      await expectView(page, data, { sort }, pageNo);
    }
  }
  // Trois villes « Paris » : à égalité de nom, l'identifiant croissant, dans les deux sens.
  const ids = data.query({ q: 'paris', sort: 'name' }).filter((c) => c.name === 'Paris').map((c) => c.id);
  expect(ids.length).toBe(3);
  for (const sort of ['name', '-name'] as const) {
    await open(page, citiesUrl({ q: 'paris', sort }));
    expect((await rowIds(page)).filter((id) => ids.includes(id)), sort).toEqual(ids.slice().sort((a, b) => a - b));
  }
});

test('F2-13 Tri par population, croissant et décroissant : égalités départagées par l\'identifiant croissant', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const sort of ['population', '-population'] as const) {
    for (const pageNo of [1, 3, 77, 120]) {
      await open(page, citiesUrl({ sort, page: pageNo }));
      await expectView(page, data, { sort }, pageNo);
    }
  }
  // Trois villes françaises à égalité : 12, 4321, 8500 dans les deux sens.
  const tie = [data.cases.cities.egal_b, data.cases.cities.egal_c, data.cases.cities.egal_a];
  for (const sort of ['population', '-population'] as const) {
    await open(page, citiesUrl({ q: 'égalité', sort }));
    expect(await rowIds(page), sort).toEqual(tie);
  }
});

test('F2-14 Tri, taille ou page refusés : form-error et aucune ligne', async ({ visitor }) => {
  const { page } = await visitor();
  for (const params of [{ sort: 'nom' }, { sort: 'pop' }, { sort: '--name' }, { size: '30' }, { size: '0' }, { size: 'abc' },
    { page: '0' }, { page: '-1' }, { page: '1.5' }, { page: 'x' }]) {
    await visit(page, citiesUrl(params));
    await expectRefusedList(page);
  }
});

test('F2-15 Taille de page : 25, 50 ou 100 lignes', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const size of [25, 50, 100]) {
    await open(page, citiesUrl({ size, page: 2 }));
    await expectView(page, data, {}, 2, size);
  }
});

test('F2-16 Pagination : page-prev, page-next, dernière page incomplète, page au-delà de la dernière vide sans erreur', async ({ visitor, data }) => {
  const { page } = await visitor();
  const q = { country: 'FR', sort: 'name' as const };
  const all = data.query(q);
  const last = Math.ceil(all.length / 50);
  expect(all.length % 50, 'la dernière page est incomplète').not.toBe(0);
  await open(page, citiesUrl({ ...q, size: 50 }));
  for (let p = 1; p < 4; p++) {
    await expect(tid(page, 'page-current')).toHaveAttribute('data-page', String(p));
    await expectView(page, data, q, p, 50);
    await clickNav(page, tid(page, 'page-next'));
  }
  await clickNav(page, tid(page, 'page-prev'));
  await expect(tid(page, 'page-current')).toHaveAttribute('data-page', '3');
  await expectView(page, data, q, 3, 50);
  await open(page, citiesUrl({ ...q, size: 50, page: last }));
  await expectView(page, data, q, last, 50);
  await expect(tid(page, 'page-next'), 'pas de page suivante sur la dernière page').toHaveCount(0);
  await expect(tid(page, 'page-prev')).toHaveCount(1);
  await open(page, citiesUrl({ ...q, size: 50, page: last + 1 }));
  await expectNoFormError(page);
  await expect(tid(page, 'city-row')).toHaveCount(0);
  expect(await resultCount(page), 'le nombre reste exact au-delà de la dernière page').toBe(all.length);
  await open(page, citiesUrl({ ...q, size: 50, page: 999999 }));
  await expect(tid(page, 'city-row')).toHaveCount(0);
});

test('F2-17 En-têtes de tri : liens croissant puis décroissant, aria-sort sur l\'en-tête trié seulement', async ({ visitor, data }) => {
  const { page } = await visitor();
  await open(page, '/cities');
  expect(await sortState(page, 'sort-population'), 'tri par défaut : population décroissante').toBe('descending');
  expect(await sortState(page, 'sort-name')).toBe('none');
  await clickNav(page, tid(page, 'sort-name'));
  expect(new URL(page.url()).searchParams.get('sort')).toBe('name');
  await expectView(page, data, { sort: 'name' });
  expect(await sortState(page, 'sort-name')).toBe('ascending');
  expect(await sortState(page, 'sort-population')).toBe('none');
  await clickNav(page, tid(page, 'sort-name'));
  await expectView(page, data, { sort: '-name' });
  expect(await sortState(page, 'sort-name')).toBe('descending');
  await clickNav(page, tid(page, 'sort-population'));
  await expectView(page, data, { sort: 'population' });
  expect(await sortState(page, 'sort-population')).toBe('ascending');
  expect(await sortState(page, 'sort-name')).toBe('none');
  await clickNav(page, tid(page, 'sort-population'));
  await expectView(page, data, { sort: '-population' });
  expect(await sortState(page, 'sort-population')).toBe('descending');
});

test('F2-18 Changer le tri, le filtre ou la taille ramène à la page 1 ; trier ou paginer garde le filtre', async ({ visitor, data }) => {
  const { page } = await visitor();
  const q = { q: 'ra', country: 'FR' };
  await open(page, citiesUrl({ ...q, page: 3 }));
  await expectView(page, data, q, 3);
  await clickNav(page, tid(page, 'sort-name'));
  await expectView(page, data, { ...q, sort: 'name' }, 1);
  await expect(tid(page, 'page-current')).toHaveAttribute('data-page', '1');
  await clickNav(page, tid(page, 'page-next'));
  await expectView(page, data, { ...q, sort: 'name' }, 2);
  // Taille changée par le formulaire.
  await tid(page, 'filter-size').selectOption('50');
  await submit(page, tid(page, 'filter-submit'));
  await expect(tid(page, 'page-current')).toHaveAttribute('data-page', '1');
  expect(await tid(page, 'city-row').count()).toBe(Math.min(50, data.query(q).length));
  // Filtre changé par le formulaire.
  await open(page, citiesUrl({ page: 4 }));
  await setField(tid(page, 'filter-q'), 'saint');
  await tid(page, 'filter-country').selectOption('FR');
  await submit(page, tid(page, 'filter-submit'));
  await expectView(page, data, { q: 'saint', country: 'FR' }, 1);
  await expect(tid(page, 'page-current')).toHaveAttribute('data-page', '1');
});

test('F2-19 L\'état est dans l\'URL : recharger rend la même vue, formulaire compris', async ({ visitor, data }) => {
  const { page } = await visitor();
  const url = citiesUrl({ q: 'sa', country: 'FR', sort: '-name', size: 50, page: 2 });
  await open(page, url);
  await expectView(page, data, { q: 'sa', country: 'FR', sort: '-name' }, 2, 50);
  await page.reload();
  await expectView(page, data, { q: 'sa', country: 'FR', sort: '-name' }, 2, 50);
  await expect(tid(page, 'filter-q')).toHaveValue('sa');
  await expect(tid(page, 'filter-country')).toHaveValue('FR');
  await expect(tid(page, 'filter-size')).toHaveValue('50');
  await expect(tid(page, 'page-current')).toHaveAttribute('data-page', '2');
});

test('F2-20 Minuscules simples hors de l\'alphabet latin, et pleine chasse', async ({ visitor, data }) => {
  const { page } = await visitor();
  await open(page, citiesUrl({ q: 'москва' }));
  expect(await rowIds(page)).toEqual([data.cases.cities.moscou]);
  await open(page, citiesUrl({ q: 'ｚénith' }));
  expect(await rowIds(page)).toEqual([data.cases.cities.pleine_chasse]);
  await open(page, citiesUrl({ q: 'zénith' }));
  expect(await rowIds(page), 'Ｚ pleine chasse n\'est pas z').toEqual([]);
});
