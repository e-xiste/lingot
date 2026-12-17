import { test, expect } from '../lib/fixtures';
import { citiesUrl, correctionsAt, expectFormError, fillCorrection, getJson, open, raw, resultCount, rowIds, submit, tid, visit } from '../lib/app';
import { BASE_URL } from '../lib/env';

/** S5 : paramètres hostiles. Jamais d'erreur du serveur ; les textes sont des littéraux (requêtes paramétrées). */

test('S5-01 Filtre q hostile : lu comme du texte littéral', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const q of ["' OR 1=1 --", '%%', '__', '\\', "'; DROP TABLE cities; --", 'a%b', '_b', '%" OR ""="', '\u0000x']) {
    const status = await visit(page, citiesUrl({ q }));
    expect(status, `q=${JSON.stringify(q)} : pas d'erreur du serveur`).toBeLessThan(500);
    if (status === 200 && (await tid(page, 'form-error').count()) === 0) {
      expect(await resultCount(page), `q=${JSON.stringify(q)}`).toBe(data.query({ q }).length);
      expect(await rowIds(page)).toEqual(data.page({ q }).map((c) => c.id));
    }
  }
});

test('S5-02 Paramètres de liste hostiles : refus propre, jamais d\'erreur du serveur', async ({ request }) => {
  const paths = [
    '/cities?page=99999999999999999999', '/cities?page=1e3', '/cities?size=25&size=100', '/cities?country[]=FR', '/cities?country=FR%27%20OR%201=1',
    '/cities?sort=population;DROP', '/cities?q=' + 'x'.repeat(10000), '/cities?q=%FF%FE', '/cities?q=%E0%A4', '/cities?page=%00', '/cities?q=a%00b',
    '/api/cities?page=99999999999999999999', '/api/cities?country=FR%27--', '/api/cities?q=%FF', '/api/cities?sort[]=name', '/api/cities/suggest?q=' + 'é'.repeat(5000),
    '/api/cities/suggest?q=%FF', '/cities/export.csv?q=%27%22', '/cities/export.json?country=%00',
  ];
  for (const path of paths) {
    const res = await raw(request, path);
    expect(res.status(), `${path} : pas d'erreur du serveur`).toBeLessThan(500);
  }
  for (const path of ['/cities?q=' + 'x'.repeat(10000), '/cities?page=1e3', '/cities?country=FR%27%20OR%201=1']) {
    const res = await raw(request, path);
    expect(await res.text(), `${path} : form-error`).toMatch(/data-testid=["']?form-error/);
  }
  for (const path of ['/api/cities?country=FR%27--', '/api/cities?page=1e3', '/api/cities?q=' + 'x'.repeat(10000)]) {
    const { status, body } = await getJson(request, path.replace(BASE_URL, ''));
    expect(status, path).toBe(400);
    expect(body).toMatchObject({ error: { code: 'invalid' } });
  }
});

test('S5-03 Suggestions : _ et % sont des caractères littéraux', async ({ request, data }) => {
  for (const q of ['_', '%', '_b', '%_', 'S_', 'sa%']) {
    const { status, body } = await getJson(request, `/api/cities/suggest?q=${encodeURIComponent(q)}`);
    expect(status, q).toBe(200);
    expect(body.rows.map((r: { id: number }) => r.id), `q=${q}`).toEqual(data.suggest(q).map((c) => c.id));
  }
});

test('S5-04 Identifiants hostiles dans le chemin : 404 ou 400, jamais une page ni une erreur du serveur', async ({ request }) => {
  for (const path of ['/cities/1%20OR%201=1', '/cities/-1', '/cities/1.5', '/cities/1e3', '/cities/%27', '/cities/0x10', '/countries/FR%27--', '/countries/%00',
    '/api/countries/%27%20OR%201=1', '/cities/1/corrections/1%20OR%201=1/withdraw']) {
    const res = await raw(request, path);
    expect([400, 404], `${path} : ${res.status()}`).toContain(res.status());
  }
});

test('S5-05 Proposition hostile : refusée proprement, rien d\'enregistré', async ({ visitor, data }) => {
  const { page } = await visitor();
  const id = data.cases.propo[24];
  for (const input of [
    { field: "name' OR '1'='1", value: 'x' },
    { field: 'population', value: "1; DROP TABLE corrections" },
    { field: 'country', value: "FR' --" },
    { field: 'name', value: 'x', comment: 'z'.repeat(5000) },
    { field: 'name', value: 'x', date: "2020-01-01' OR 1=1" },
  ]) {
    const before = (await correctionsAt(page, id)).map((r) => r.id);
    await fillCorrection(page, input);
    await submit(page, tid(page, 'correction-submit'));
    await expectFormError(page);
    expect((await correctionsAt(page, id)).map((r) => r.id), JSON.stringify(input).slice(0, 80)).toEqual(before);
  }
  await open(page, '/');
});
