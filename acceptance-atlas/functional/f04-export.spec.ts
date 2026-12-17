import type { APIRequestContext } from '@playwright/test';
import { test, expect } from '../lib/fixtures';
import { citiesUrl, getJson, open, raw, tid } from '../lib/app';
import { parseCsv, type City, type Dataset, type Query } from '../lib/dataset';
import { BASE_URL } from '../lib/env';

/** F4 : export de la vue courante en CSV ou JSON (annexes A.1 et B). JavaScript coupé : des liens. */

function expectSameCities(got: { id: number; name: string; country: string; population: number; lat: number; lon: number }[], want: City[], label: string) {
  expect(got.map((r) => r.id), `${label} : identifiants dans l'ordre du tri`).toEqual(want.map((c) => c.id));
  got.forEach((r, i) => {
    const c = want[i];
    expect({ name: r.name, country: r.country, population: r.population }, `${label} : ville ${c.id}`).toEqual({ name: c.name, country: c.country, population: c.population });
    expect(Math.abs(r.lat - c.lat) < 1e-6 && Math.abs(r.lon - c.lon) < 1e-6, `${label} : coordonnées de ${c.id}`).toBe(true);
  });
}

async function readCsvExport(request: APIRequestContext, href: string) {
  const res = await request.get(new URL(href, BASE_URL).href, { failOnStatusCode: false });
  expect(res.status(), `GET ${href}`).toBe(200);
  expect(res.headers()['content-type'] ?? '', 'type text/csv').toMatch(/^text\/csv\b/i);
  expect(res.headers()['content-disposition'] ?? '', 'Content-Disposition: attachment').toMatch(/^\s*attachment\b/i);
  const text = (await res.body()).toString('utf8').replace(/^﻿/, '');
  const rows = parseCsv(text).filter((r) => !(r.length === 1 && r[0] === ''));
  expect(rows[0], 'en-tête').toEqual(['id', 'name', 'country', 'population', 'lat', 'lon']);
  return rows.slice(1).map((r) => {
    expect(r.length, `six champs : ${JSON.stringify(r)}`).toBe(6);
    return { id: Number(r[0]), name: r[1], country: r[2], population: Number(r[3]), lat: Number(r[4]), lon: Number(r[5]) };
  });
}

async function readJsonExport(request: APIRequestContext, href: string) {
  const res = await request.get(new URL(href, BASE_URL).href, { failOnStatusCode: false });
  expect(res.status(), `GET ${href}`).toBe(200);
  expect(res.headers()['content-type'] ?? '', 'type application/json').toMatch(/^application\/json\b/i);
  expect(res.headers()['content-disposition'] ?? '', 'Content-Disposition: attachment').toMatch(/^\s*attachment\b/i);
  const body = JSON.parse((await res.body()).toString('utf8'));
  expect(Array.isArray(body.rows), 'corps {"rows": [...]}').toBe(true);
  return body.rows as { id: number; name: string; country: string; population: number; lat: number; lon: number }[];
}

async function exportLinks(page: import('@playwright/test').Page) {
  const href = async (id: string) => {
    const h = await tid(page, id).evaluate((e) => (e.closest('a[href]') ?? e.querySelector('a[href]'))?.getAttribute('href') ?? null);
    expect(h, `${id} est un lien`).not.toBeNull();
    return h!;
  };
  return { csv: await href('export-csv'), json: await href('export-json') };
}

function expectView(data: Dataset, q: Query): City[] {
  return data.query(q).slice(0, 10000);
}

test('F4-01 Sans JavaScript, le menu d\'export est une liste de liens visibles', async ({ visitor }) => {
  const { page } = await visitor();
  await open(page, '/cities');
  await expect(tid(page, 'export-csv')).toBeVisible();
  await expect(tid(page, 'export-json')).toBeVisible();
  await exportLinks(page);
});

test('F4-02 Export CSV de la vue par défaut : en-tête, toutes les villes dans l\'ordre du tri, champs à guillemets', async ({ visitor, data }) => {
  const { page, request } = await visitor();
  await open(page, '/cities');
  const rows = await readCsvExport(request, (await exportLinks(page)).csv);
  expectSameCities(rows, expectView(data, {}), 'CSV');
  // Les noms à virgule, guillemets et balisage reviennent intacts.
  for (const key of ['virgule', 'guillemets', 'balise', 'washington', 'xss']) {
    const c = data.city(key);
    expect(rows.find((r) => r.id === c.id)?.name, key).toBe(c.name);
  }
});

test('F4-03 Export JSON de la vue par défaut', async ({ visitor, data }) => {
  const { page, request } = await visitor();
  await open(page, '/cities');
  const rows = await readJsonExport(request, (await exportLinks(page)).json);
  expectSameCities(rows, expectView(data, {}), 'JSON');
});

test('F4-04 L\'export suit le filtre et le tri de la vue, sans la pagination', async ({ visitor, data }) => {
  const { page, request } = await visitor();
  for (const [q, label] of [
    [{ q: 'ra', country: 'FR', sort: 'name' }, 'nom et pays, tri par nom'],
    [{ country: data.cases.big, sort: '-name' }, 'pays, tri décroissant'],
    [{ q: 'égalité', sort: 'population' }, 'égalités'],
    [{ sort: 'population' }, 'tout, population croissante'],
  ] as const) {
    await open(page, citiesUrl({ ...q, size: 50, page: 2 }));
    const links = await exportLinks(page);
    expectSameCities(await readCsvExport(request, links.csv), expectView(data, q), `CSV ${label}`);
    expectSameCities(await readJsonExport(request, links.json), expectView(data, q), `JSON ${label}`);
  }
});

test('F4-05 Téléchargement par le lien : un fichier en pièce jointe', async ({ visitor, data }) => {
  const { page } = await visitor();
  await open(page, citiesUrl({ country: 'MC' }));
  const [download] = await Promise.all([page.waitForEvent('download'), tid(page, 'export-csv').click()]);
  const text = await (await download.createReadStream()).toArray().then((chunks) => Buffer.concat(chunks).toString('utf8'));
  const ids = parseCsv(text.replace(/^﻿/, '')).slice(1).filter((r) => r.length === 6).map((r) => Number(r[0]));
  expect(ids).toEqual(data.query({ country: 'MC' }).map((c) => c.id));
});

test('F4-06 Exports appelés directement : paramètres de /cities, page et taille sans effet', async ({ request, data }) => {
  const rowsJson = async (path: string) => {
    const { status, body } = await getJson(request, path);
    expect(status, path).toBe(200);
    return body.rows;
  };
  expectSameCities(await rowsJson('/cities/export.json?country=US&sort=name'), data.query({ country: 'US', sort: 'name' }), 'JSON US');
  expectSameCities(await rowsJson('/cities/export.json?q=SAINT&page=3&size=25'), data.query({ q: 'saint' }), 'JSON saint');
  expectSameCities(await readCsvExport(request, '/cities/export.csv?q=bourg&sort=-population'), data.query({ q: 'bourg' }), 'CSV bourg');
});

test('F4-07 Export avec un paramètre refusé : 400 {"error": {"code": "invalid"}}', async ({ request }) => {
  for (const path of ['/cities/export.csv?sort=x', '/cities/export.json?country=QQ', '/cities/export.csv?q=a', '/cities/export.json?q=' + 'x'.repeat(51)]) {
    const res = await raw(request, path);
    expect(res.status(), path).toBe(400);
    const body = JSON.parse((await res.body()).toString('utf8'));
    expect(body, path).toMatchObject({ error: { code: 'invalid' } });
  }
});
