import { test, expect } from '../lib/fixtures';
import { expectShownNumber, open, raw, tid, visit } from '../lib/app';
import { cmpCodePoints } from '../lib/env';

/** F1 : liste des pays, page d'un pays, graphique des dix plus grandes villes. JavaScript coupé. */

const hrefPath = (h: string | null) => new URL(h ?? '', 'http://x').pathname;

test('F1-01 Accueil : les cinq pays les plus peuplés, par population décroissante, avec un lien vers leur page', async ({ visitor, data }) => {
  const { page } = await visitor();
  await open(page, '/');
  const want = data.topCountries().map((c) => c.code);
  const rows = tid(page, 'top-country');
  await expect(rows).toHaveCount(5);
  expect(await rows.evaluateAll((els) => els.map((e) => e.getAttribute('data-code')))).toEqual(want);
  for (const [i, code] of want.entries()) {
    const hrefs = await rows.nth(i).locator('a[href]').evaluateAll((els) => els.map((e) => e.getAttribute('href')));
    expect(hrefs.map(hrefPath), `lien vers /countries/${code}`).toContain(`/countries/${code}`);
  }
});

test('F1-02 Accueil : les cinq villes les plus peuplées, égalité départagée par l\'identifiant, avec un lien vers leur page', async ({ visitor, data }) => {
  const { page } = await visitor();
  await open(page, '/');
  const want = data.topCities().map((c) => c.id);
  // Le jeu place deux villes à égalité au cinquième rang : la plus petite identifiant passe.
  expect(want[4]).toBe(data.cases.cities.shanghai);
  const rows = tid(page, 'top-city');
  await expect(rows).toHaveCount(5);
  expect((await rows.evaluateAll((els) => els.map((e) => e.getAttribute('data-city-id')))).map(Number)).toEqual(want);
  for (const [i, id] of want.entries()) {
    const hrefs = await rows.nth(i).locator('a[href]').evaluateAll((els) => els.map((e) => e.getAttribute('href')));
    expect(hrefs.map(hrefPath), `lien vers /cities/${id}`).toContain(`/cities/${id}`);
  }
});

test('F1-03 /countries : tous les pays, par ordre des points de code du nom, chacun lié à sa page', async ({ visitor, data }) => {
  const { page } = await visitor();
  await open(page, '/countries');
  const want = data.countries.slice().sort((a, b) => cmpCodePoints(a.name, b.name)).map((c) => c.code);
  const rows = tid(page, 'country-row');
  await expect(rows).toHaveCount(249);
  expect(await rows.evaluateAll((els) => els.map((e) => e.getAttribute('data-code')))).toEqual(want);
  const links = await rows.evaluateAll((els) => els.map((e) => Array.from(e.querySelectorAll('a[href]')).map((a) => a.getAttribute('href'))));
  links.forEach((hrefs, i) => expect(hrefs.map(hrefPath), `ligne ${want[i]}`).toContain(`/countries/${want[i]}`));
});

test('F1-04 Page d\'un pays : nom, population, superficie et nombre exact de villes', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const code of [data.cases.big, 'MC', 'BO', 'AX']) {
    const c = data.country(code);
    await open(page, `/countries/${code}`);
    await expect(tid(page, 'country-name')).toHaveText(c.name);
    await expect(tid(page, 'country-population')).toHaveAttribute('data-value', String(c.population));
    await expect(tid(page, 'country-area')).toHaveAttribute('data-value', String(c.area));
    await expect(tid(page, 'country-city-count')).toHaveAttribute('data-value', String(data.citiesOf(code).length));
  }
});

test('F1-05 Page d\'un pays : les chiffres sont écrits en français (espace insécable entre les milliers), les data-* bruts', async ({ visitor, data }) => {
  const { page } = await visitor();
  const c = data.country(data.cases.big);
  await open(page, `/countries/${c.code}`);
  await expectShownNumber(page, tid(page, 'country-population'), c.population);
  await expectShownNumber(page, tid(page, 'country-area'), c.area);
  await expectShownNumber(page, tid(page, 'country-city-count'), data.citiesOf(c.code).length);
});

test('F1-06 Graphique : un SVG nommé, rendu par le serveur, des dix villes les plus peuplées par population décroissante', async ({ visitor, data }) => {
  const { page, request } = await visitor();
  const code = data.cases.big;
  const want = data.citiesOf(code).slice(0, 10);
  await open(page, `/countries/${code}`);
  const chart = tid(page, 'city-chart');
  await expect(chart).toHaveCount(1);
  expect(await chart.evaluate((e) => e.tagName.toLowerCase()), 'city-chart est un élément svg').toBe('svg');
  const name = await chart.evaluate((el) => {
    const label = el.getAttribute('aria-label');
    if (label && label.trim()) return label;
    const by = (el.getAttribute('aria-labelledby') || '').split(/\s+/).map((id) => document.getElementById(id)?.textContent ?? '').join(' ');
    if (by.trim()) return by;
    return el.querySelector(':scope > title')?.textContent ?? '';
  });
  expect(name.trim(), 'le graphique a un titre accessible').not.toBe('');
  const bars = tid(chart, 'chart-bar');
  expect((await bars.evaluateAll((els) => els.map((e) => e.getAttribute('data-city-id')))).map(Number)).toEqual(want.map((c) => c.id));
  expect(await bars.evaluateAll((els) => els.map((e) => e.getAttribute('data-value')))).toEqual(want.map((c) => String(c.population)));
  // Rendu côté serveur : les barres sont dans le HTML reçu.
  const html = await (await raw(request, `/countries/${code}`)).text();
  expect((html.match(/data-testid=["']?chart-bar\b/g) ?? []).length, 'barres présentes dans le HTML du serveur').toBe(10);
});

test('F1-07 Graphique : le tableau city-chart-table donne les mêmes villes', async ({ visitor, data }) => {
  const { page } = await visitor();
  const code = data.cases.big;
  const want = data.citiesOf(code).slice(0, 10);
  await open(page, `/countries/${code}`);
  const table = tid(page, 'city-chart-table');
  expect(await table.evaluate((e) => e.tagName.toLowerCase())).toBe('table');
  const rows = await table.evaluate((t) => Array.from(t.querySelectorAll('tr')).filter((r) => r.querySelector('td')).map((r) => r.textContent ?? ''));
  expect(rows.length, 'dix lignes de données').toBe(10);
  want.forEach((c, i) => expect(rows[i], `ligne ${i + 1}`).toContain(c.name));
});

test('F1-08 Graphique d\'un pays de moins de dix villes : une barre par ville ; pays sans ville : zéro', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const code of data.cases.few) {
    const want = data.citiesOf(code);
    await open(page, `/countries/${code}`);
    expect((await tid(page, 'chart-bar').evaluateAll((els) => els.map((e) => e.getAttribute('data-city-id')))).map(Number), code).toEqual(want.map((c) => c.id));
  }
  for (const code of data.cases.empty) {
    await open(page, `/countries/${code}`);
    await expect(tid(page, 'country-city-count')).toHaveAttribute('data-value', '0');
    await expect(tid(page, 'chart-bar')).toHaveCount(0);
  }
});

test('F1-09 Page d\'un pays : le lien country-cities mène à /cities?country={code}', async ({ visitor, data }) => {
  const { page } = await visitor();
  await open(page, '/countries/MC');
  const href = await tid(page, 'country-cities').getAttribute('href');
  const u = new URL(href ?? '', 'http://x');
  expect(u.pathname).toBe('/cities');
  expect(u.searchParams.get('country')).toBe('MC');
  await page.goto(href!);
  expect((await tid(page, 'city-row').evaluateAll((els) => els.map((e) => e.getAttribute('data-country'))))).toEqual(data.citiesOf('MC').map(() => 'MC'));
});

test('F1-10 Un pays inconnu répond 404', async ({ visitor }) => {
  const { page } = await visitor();
  expect(await visit(page, '/countries/QQ')).toBe(404);
  expect(await visit(page, '/countries/FRA')).toBe(404);
});
