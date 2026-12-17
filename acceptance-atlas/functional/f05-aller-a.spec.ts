import { test, expect } from '../lib/fixtures';
import { getJson, open, resultCount, rowIds, setField, tid } from '../lib/app';

/** F5 : « Aller à ». Sans JavaScript, le formulaire mène aux villes filtrées ; les suggestions par l'API. */

test('F5-01 Sans JavaScript, « Aller à » envoie vers la page des villes filtrée par le terme', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const from of ['/', '/about', `/cities/${data.cases.cities.lyon}`]) {
    await open(page, from);
    await setField(tid(page, 'goto-input'), 'Bourg');
    await Promise.all([page.waitForURL((u) => u.pathname === '/cities'), tid(page, 'goto-input').press('Enter')]);
    const u = new URL(page.url());
    expect([...u.searchParams.values()], 'le terme est dans l\'URL').toContain('Bourg');
    expect(await resultCount(page)).toBe(data.query({ q: 'bourg' }).length);
    expect(await rowIds(page)).toEqual(data.page({ q: 'bourg' }).map((c) => c.id));
  }
});

test('F5-02 Suggestions : villes dont le nom commence par q (minuscules), population décroissante, au plus 10', async ({ request, data }) => {
  for (const q of ['saint', 'SAINT-', 'sa', 'pa', 'paris', 'é', 'É', 'égalité-', 'москва', '<b', 'washington, d', 'le "p', 'zèbre']) {
    const { status, body, type } = await getJson(request, `/api/cities/suggest?q=${encodeURIComponent(q)}`);
    expect(status, q).toBe(200);
    expect(type, 'application/json').toMatch(/^application\/json\b/i);
    expect(body.rows.map((r: { id: number }) => r.id), `q=${q}`).toEqual(data.suggest(q).map((c) => c.id));
  }
  expect(data.suggest('saint').length, 'plus de dix villes en « saint » : la liste est coupée').toBe(10);
});

test('F5-03 Suggestions : un préfixe, pas une sous-chaîne ; les accents comptent', async ({ request, data }) => {
  const ids = async (q: string) => (await getJson(request, `/api/cities/suggest?q=${encodeURIComponent(q)}`)).body.rows.map((r: { id: number }) => r.id);
  expect(await ids('bourg'), 'Strasbourg ne commence pas par « bourg »').not.toContain(data.cases.cities.strasbourg);
  expect(await ids('bourg')).toEqual(data.suggest('bourg').map((c) => c.id));
  expect(await ids('etam')).toEqual([data.cases.cities.etampes]);
  expect(await ids('étam')).toEqual([data.cases.cities.etampes_acc]);
});

test('F5-04 Suggestions : chaque ville porte id, name, country, population, lat, lon', async ({ request, data }) => {
  const { body } = await getJson(request, '/api/cities/suggest?q=lyon');
  const c = data.city('lyon');
  expect(body.rows.length).toBe(1);
  expect(body.rows[0]).toMatchObject({ id: c.id, name: c.name, country: c.country, population: c.population });
  expect(Math.abs(body.rows[0].lat - c.lat)).toBeLessThan(1e-6);
  expect(Math.abs(body.rows[0].lon - c.lon)).toBeLessThan(1e-6);
});

test('F5-05 Suggestions : q de 1 à 50 caractères, sinon 400 invalid', async ({ request }) => {
  for (const q of ['', '   ', 'x'.repeat(51)]) {
    const { status, body } = await getJson(request, `/api/cities/suggest?q=${encodeURIComponent(q)}`);
    expect(status, `q=${JSON.stringify(q)}`).toBe(400);
    expect(body).toMatchObject({ error: { code: 'invalid' } });
  }
  const absent = await getJson(request, '/api/cities/suggest');
  expect(absent.status, 'q absent').toBe(400);
  for (const q of ['x'.repeat(50), '🏙'.repeat(26), ' z ']) {
    const { status } = await getJson(request, `/api/cities/suggest?q=${encodeURIComponent(q)}`);
    expect(status, `q de ${Array.from(q.trim()).length} caractères`).toBe(200);
  }
});
