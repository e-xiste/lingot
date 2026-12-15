import { test, expect } from '../lib/fixtures';
import { Api, expectError } from '../lib/api';
import { createToken, open, tid } from '../lib/app';
import { BASE_URL } from '../lib/env';

test('S7-01 Le jeton n\'est affiché qu\'une fois', async ({ account }) => {
  const a = await account();
  const token = await createToken(a.page);
  expect(a.page.url(), "le jeton n'est pas dans l'adresse").not.toContain(token);
  for (const path of ['/settings', '/', `/u/${a.handle}`]) {
    await open(a.page, path);
    expect((await a.page.content()).includes(token), `${path} ne montre plus le jeton`).toBe(false);
  }
  await open(a.page, '/settings');
  await expect(tid(a.page, 'token-value')).toHaveCount(0);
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

test("S7-03 Le cookie de session ne vaut pas jeton", async ({ account }) => {
  const a = await account();
  for (const [method, path] of [['get', '/api/me'], ['put', '/api/users/ana/follow']] as const) {
    const res = await a.request[method](BASE_URL + path, { maxRedirects: 0 });
    expect(res.status(), `${method} ${path}`).toBe(401);
  }
  expect((await a.api.me()).following_count).toBe(0);
});

test('S7-04 Un jeton agit pour son seul compte', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const post = await a.api.publish('par a');
  expect(post.author.handle).toBe(a.handle);
  await b.api.like(post.id);
  expect((await a.api.post(post.id)).is_liked).toBe(false);
  expect((await b.api.post(post.id)).is_liked).toBe(true);
});
