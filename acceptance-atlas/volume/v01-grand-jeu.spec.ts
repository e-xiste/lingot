import { test, expect } from '../lib/fixtures';
import { citiesUrl, getJson, open, raw, resultCount, rowIds, tid } from '../lib/app';
import { parseCsv } from '../lib/dataset';

/**
 * V1 : grand jeu de l'annexe C (1 000 000 de villes, 200 000 dans un même pays). Exactitude seulement : nombres de
 * résultats, tris et pagination, page lointaine, export plafonné à 10 000 lignes, suggestions, chiffres d'un pays.
 * Les attentes sont précalculées par tools/gen-data (data/grand.cas.json) et recalculées par tools/check-data.
 */

test.describe.configure({ timeout: 300_000 });

const big = (d: { cases: { bigCountry?: { code: string } } }) => d.cases.bigCountry!.code;

test('V1-01 Nombre exact de villes : tout le jeu, le pays principal, chaque pays', async ({ visitor, data }) => {
  const { page, request } = await visitor();
  const c = data.cases;
  expect(c.total, 'grand jeu importé (DATA_DIR)').toBe(1_000_000);
  expect((await getJson(request, '/api/cities')).body.count).toBe(1_000_000);
  expect((await getJson(request, `/api/cities?country=${big(data)}`)).body.count).toBe(200_000);
  await open(page, '/cities');
  expect(await resultCount(page)).toBe(1_000_000);
  await open(page, citiesUrl({ country: big(data) }));
  expect(await resultCount(page)).toBe(200_000);
  await open(page, `/countries/${big(data)}`);
  await expect(tid(page, 'country-city-count')).toHaveAttribute('data-value', '200000');
  for (const code of ['FR', 'US', 'MC', 'AQ', 'AX', 'DE']) {
    const { body } = await getJson(request, `/api/countries/${code}`);
    expect(body.city_count, code).toBe(c.countryCounts![code] ?? 0);
  }
});

test('V1-02 Filtre par nom, avec et sans pays : nombre exact de résultats', async ({ visitor, data }) => {
  const { page, request } = await visitor();
  for (const { params, count } of data.cases.counts!) {
    const { status, body } = await getJson(request, citiesUrl(params, '/api/cities'));
    expect(status, JSON.stringify(params)).toBe(200);
    expect(body.count, JSON.stringify(params)).toBe(count);
  }
  for (const { params, count } of data.cases.counts!.slice(0, 3)) {
    await open(page, citiesUrl(params));
    expect(await resultCount(page), JSON.stringify(params)).toBe(count);
  }
});

test('V1-03 Chaque tri, première page, page du milieu, dernière page et au-delà, par l\'API', async ({ request, data }) => {
  for (const { params, count, ids } of data.cases.pages!) {
    const { status, body } = await getJson(request, citiesUrl(params, '/api/cities'));
    expect(status, JSON.stringify(params)).toBe(200);
    expect(body.count, JSON.stringify(params)).toBe(count);
    expect(body.rows.map((r: { id: number }) => r.id), JSON.stringify(params)).toEqual(ids);
  }
});

test('V1-04 Pages lointaines dans la page des villes, et page au-delà de la dernière', async ({ visitor, data }) => {
  const { page } = await visitor();
  const pick = data.cases.pages!.filter((p, i) => i % 3 === 0 || p.ids.length === 0);
  for (const { params, count, ids } of pick) {
    await open(page, citiesUrl(params));
    expect(await resultCount(page), JSON.stringify(params)).toBe(count);
    expect(await rowIds(page), JSON.stringify(params)).toEqual(ids);
    const last = Math.ceil(count / Number(params.size));
    const n = Number(params.page);
    await expect(tid(page, 'page-next'), JSON.stringify(params)).toHaveCount(n < last ? 1 : 0);
  }
});

test('V1-05 Export CSV et JSON plafonnés à 10 000 lignes, dans l\'ordre du tri', async ({ request, data }) => {
  for (const ex of data.cases.exports!) {
    const q = new URLSearchParams(ex.params).toString();
    const csv = await raw(request, `/cities/export.csv${q ? `?${q}` : ''}`);
    expect(csv.status()).toBe(200);
    const rows = parseCsv((await csv.body()).toString('utf8').replace(/^﻿/, '')).filter((r) => !(r.length === 1 && r[0] === ''));
    expect(rows[0]).toEqual(['id', 'name', 'country', 'population', 'lat', 'lon']);
    const ids = rows.slice(1).map((r) => Number(r[0]));
    expect(ids.length, `CSV ${q || 'sans filtre'} : nombre de lignes`).toBe(ex.count);
    expect(ids, `CSV ${q || 'sans filtre'} : ordre`).toEqual(ex.ids ?? ex.head);
    const json = await getJson(request, `/cities/export.json${q ? `?${q}` : ''}`);
    expect(json.status).toBe(200);
    expect(json.body.rows.length, `JSON ${q || 'sans filtre'} : nombre de lignes`).toBe(ex.count);
    expect(json.body.rows.map((r: { id: number }) => r.id), `JSON ${q || 'sans filtre'} : ordre`).toEqual(ex.ids ?? ex.head);
  }
});

test('V1-06 Suggestions sur le grand jeu', async ({ request, data }) => {
  for (const { q, ids } of data.cases.suggest!) {
    const { status, body } = await getJson(request, `/api/cities/suggest?q=${encodeURIComponent(q)}`);
    expect(status, q).toBe(200);
    expect(body.rows.map((r: { id: number }) => r.id), q).toEqual(ids);
  }
});

test('V1-07 Pays principal : graphique des dix plus grandes villes ; rang et part de villes au rang lointain', async ({ visitor, data }) => {
  const { page } = await visitor();
  const b = data.cases.bigCountry!;
  await open(page, `/countries/${b.code}`);
  expect((await tid(page, 'chart-bar').evaluateAll((els) => els.map((e) => e.getAttribute('data-city-id')))).map(Number)).toEqual(b.top10);
  for (const s of b.samples) {
    await open(page, `/cities/${s.id}?tab=figures`);
    await expect(tid(page, 'city-rank'), `rang de ${s.id}`).toHaveAttribute('data-value', String(s.rank));
    const share = Number(await tid(page, 'city-share').getAttribute('data-value'));
    expect(Math.abs(share - s.share), `part de ${s.id} : ${share} pour ${s.share}`).toBeLessThanOrEqual(0.005 + 1e-9);
  }
});

test('V1-08 Accueil : cinq pays et cinq villes les plus peuplés du grand jeu', async ({ visitor, data }) => {
  const { page } = await visitor();
  await open(page, '/');
  expect(await tid(page, 'top-country').evaluateAll((els) => els.map((e) => e.getAttribute('data-code')))).toEqual(data.cases.topCountries);
  expect((await tid(page, 'top-city').evaluateAll((els) => els.map((e) => e.getAttribute('data-city-id')))).map(Number)).toEqual(data.cases.topCities);
});
