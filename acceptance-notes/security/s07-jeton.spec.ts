import { test, expect } from '../lib/fixtures';
import { Api, expectError } from '../lib/api';
import { createToken, open, tid } from '../lib/app';
import { BASE_URL } from '../lib/env';

test("S7-01 Le jeton n'est affiché qu'une fois", async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Jeton');
  const token = await createToken(a.page);
  expect(a.page.url(), "le jeton n'est pas dans l'adresse").not.toContain(token);
  for (const path of ['/settings', '/', `/notebooks/${nb.id}`]) {
    await open(a.page, path);
    expect((await a.page.content()).includes(token), `${path} ne montre plus le jeton`).toBe(false);
  }
  await open(a.page, '/settings');
  await expect(tid(a.page, 'token-value')).toHaveCount(0);
  expect((await new Api(token).me()).email.toLowerCase()).toBe(a.email.toLowerCase());
});

test('S7-02 Un jeton tronqué, altéré ou mal présenté est refusé', async ({ account }) => {
  const a = await account();
  const t = a.api.token!;
  expect(t.length, 'un jeton ne se devine pas').toBeGreaterThanOrEqual(16);
  const last = t.at(-1) === 'a' ? 'b' : 'a';
  for (const bad of [t.slice(0, -1), t.slice(1), t.slice(0, 8), `${t}x`, t.slice(0, -2) + last + last, "' OR '1'='1"]) {
    expectError(await new Api(bad).call('GET', '/api/me'), 401, 'unauthorized', bad.length.toString());
  }
  for (const header of [t, `Basic ${t}`, 'Bearer', 'Bearer ']) {
    expectError(await new Api(null, { Authorization: header }).call('GET', '/api/me'), 401, 'unauthorized', header.slice(0, 6));
  }
  for (const q of [`?token=${t}`, `?access_token=${t}`]) expectError(await new Api(null).call('GET', `/api/me${q}`), 401, 'unauthorized');
});

test('S7-03 Le cookie de session ne vaut pas jeton', async ({ account }) => {
  const a = await account();
  for (const [method, path] of [['get', '/api/me'], ['post', '/api/notebooks']] as const) {
    const res = await a.request[method](BASE_URL + path, { maxRedirects: 0, data: method === 'post' ? { name: 'par cookie' } : undefined, failOnStatusCode: false });
    expect(res.status(), `${method} ${path}`).toBe(401);
  }
  expect(await a.api.notebooks()).toEqual([]);
});

test('S7-04 Un jeton agit pour son seul compte', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const nb = await a.api.createNotebook('à a');
  expect(nb.role).toBe('owner');
  expect(await b.api.notebooks()).toEqual([]);
  expectError(await b.api.call('GET', `/api/notebooks/${nb.id}`), 404, 'not_found');
});
