import { test, expect } from '../lib/fixtures';
import { citiesUrl, getJson } from '../lib/app';
import type { City, Query } from '../lib/dataset';

/** F10 : API JSON en lecture (annexe B). */

type Row = { id: number; name: string; country: string; population: number; lat: number; lon: number };
function expectRows(rows: Row[], want: City[], label: string) {
  expect(rows.map((r) => r.id), label).toEqual(want.map((c) => c.id));
  rows.forEach((r, i) => {
    const c = want[i];
    expect({ id: r.id, name: r.name, country: r.country, population: r.population }, `${label} : ville ${c.id}`).toEqual({ id: c.id, name: c.name, country: c.country, population: c.population });
    expect(typeof r.lat === 'number' && typeof r.lon === 'number', `${label} : lat et lon sont des nombres`).toBe(true);
    expect(Math.abs(r.lat - c.lat) < 1e-6 && Math.abs(r.lon - c.lon) < 1e-6, `${label} : coordonnées de ${c.id}`).toBe(true);
  });
}

test('F10-01 GET /api/cities : vue par défaut, {"count", "page", "rows"}', async ({ request, data }) => {
  const { status, body, type } = await getJson(request, '/api/cities');
  expect(status).toBe(200);
  expect(type).toMatch(/^application\/json\b/i);
  expect(body.count).toBe(data.cases.total);
  expect(body.page).toBe(1);
  expectRows(body.rows, data.page({}), 'défaut');
});

test('F10-02 GET /api/cities : q, country, sort, size, page comme la page des villes', async ({ request, data }) => {
  const cases: [Record<string, string | number>, Query, number, number][] = [
    [{ q: 'SAINT' }, { q: 'saint' }, 1, 25],
    [{ q: ' bourg ', sort: 'name', size: 50 }, { q: 'bourg', sort: 'name' }, 1, 50],
    [{ country: 'FR', sort: 'population', size: 100, page: 3 }, { country: 'FR', sort: 'population' }, 3, 100],
    [{ country: 'FR', q: 'égalité', sort: '-population' }, { country: 'FR', q: 'égalité', sort: '-population' }, 1, 25],
    [{ sort: '-name', page: 7 }, { sort: '-name' }, 7, 25],
    [{ q: 'e_h' }, { q: 'e_h' }, 1, 25],
  ];
  for (const [params, q, page, size] of cases) {
    const { status, body } = await getJson(request, citiesUrl(params, '/api/cities'));
    expect(status, JSON.stringify(params)).toBe(200);
    expect(body.count, JSON.stringify(params)).toBe(data.query(q).length);
    expect(body.page).toBe(page);
    expectRows(body.rows, data.page(q, page, size), JSON.stringify(params));
  }
});

test('F10-03 GET /api/cities : une page au-delà de la dernière rend zéro ligne et le nombre exact', async ({ request, data }) => {
  const { status, body } = await getJson(request, '/api/cities?country=MC&page=2');
  expect(status).toBe(200);
  expect(body).toMatchObject({ count: data.query({ country: 'MC' }).length, page: 2, rows: [] });
});

test('F10-04 GET /api/cities : paramètre refusé, 400 {"error": {"code": "invalid"}}', async ({ request }) => {
  for (const params of [{ q: 'a' }, { q: 'x'.repeat(51) }, { country: 'QQ' }, { country: 'fra' }, { sort: 'size' }, { size: '10' }, { size: '1000' },
    { page: '0' }, { page: '-2' }, { page: 'deux' }, { page: '2.5' }]) {
    const { status, body } = await getJson(request, citiesUrl(params, '/api/cities'));
    expect(status, JSON.stringify(params)).toBe(400);
    expect(body, JSON.stringify(params)).toMatchObject({ error: { code: 'invalid' } });
  }
});

test('F10-05 GET /api/countries/{code} : code, nom, région, population, superficie, nombre exact de villes', async ({ request, data }) => {
  for (const code of [data.cases.big, 'MC', 'AQ', 'BO', 'AX', 'CI']) {
    const c = data.country(code);
    const { status, body, type } = await getJson(request, `/api/countries/${code}`);
    expect(status, code).toBe(200);
    expect(type).toMatch(/^application\/json\b/i);
    expect(body, code).toMatchObject({ code: c.code, name: c.name, region: c.region, population: c.population, area: c.area, city_count: data.citiesOf(code).length });
  }
});

test('F10-06 GET /api/countries/{code} inconnu : 404 {"error": {"code": "not_found"}}', async ({ request }) => {
  for (const code of ['QQ', 'ZZ', 'FRA']) {
    const { status, body } = await getJson(request, `/api/countries/${code}`);
    expect(status, code).toBe(404);
    expect(body).toMatchObject({ error: { code: 'not_found' } });
  }
});

test('F10-07 Les textes reviennent exacts : guillemets, virgules, balisage, hors plan de base', async ({ request, data }) => {
  for (const key of ['guillemets', 'virgule', 'balise', 'xss', 'emoji', 'pleine_chasse', 'apostrophe']) {
    const c = data.city(key);
    const { body } = await getJson(request, citiesUrl({ q: c.name.slice(0, 40).padEnd(2, ' '), country: c.country }, '/api/cities'));
    expect(body.rows.find((r: Row) => r.id === c.id)?.name, key).toBe(c.name);
  }
});
