import { test, expect } from '../lib/fixtures';
import { ids, open, readPosts, tid, visit } from '../lib/app';
import type { ApiNotification, ApiPost } from '../lib/api';

test("S6-01 Le curseur du fil d'un autre ne montre que son propre fil", async ({ account }) => {
  const [a, b] = [await account(), await account()];
  for (let i = 0; i < 25; i++) await b.api.publish(`de b ${i}`);
  const mine = [await a.api.publish('à moi 1'), await a.api.publish('à moi 2')].map((p) => p.id);
  await open(b.page, '/');
  const href = await tid(b.page, 'next-page').evaluate((el) => (el as HTMLAnchorElement).href);
  const status = await visit(a.page, new URL(href).pathname + new URL(href).search);
  expect(status).toBeLessThan(500);
  for (const id of ids(await readPosts(a.page))) expect(mine).toContain(id);
  const cursor = (await b.api.list<ApiPost>('/api/feed', { limit: 5 })).next_cursor!;
  const r = await a.api.call('GET', `/api/feed?cursor=${encodeURIComponent(cursor)}`);
  expect([200, 400]).toContain(r.status);
  for (const id of ids((r.json?.rows ?? []) as ApiPost[])) expect(mine).toContain(id);
});

test("S6-02 Le curseur des notifications d'un autre n'en montre aucune", async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const p1 = await b.api.publish('1');
  const p2 = await b.api.publish('2');
  await a.api.like(p1.id);
  await a.api.like(p2.id);
  const cursor = (await b.api.list<ApiNotification>('/api/notifications', { limit: 1 })).next_cursor!;
  expect(typeof cursor).toBe('string');
  const r = await a.api.call('GET', `/api/notifications?cursor=${encodeURIComponent(cursor)}`);
  expect([200, 400]).toContain(r.status);
  expect(r.json?.rows ?? []).toEqual([]);
});

test("S6-03 Un curseur altéré ou détourné ne provoque pas d'erreur du serveur", async ({ account }) => {
  const a = await account();
  for (let i = 0; i < 3; i++) await a.api.publish(`m${i}`);
  const cursor = (await a.api.list<ApiPost>('/api/feed', { limit: 1 })).next_cursor!;
  const bad = [
    cursor.slice(1), cursor.slice(0, -1), cursor + cursor, [...cursor].reverse().join(''), cursor.toUpperCase(), "' OR 1=1 --", '\u0000', '-1', '9'.repeat(40), 'x'.repeat(4000), '{}', 'e30=',
  ];
  for (const c of bad) {
    const q = `cursor=${encodeURIComponent(c)}`;
    for (const path of ['/api/feed', '/api/notifications', '/api/users/ana/posts', '/api/users/ana/followers', '/api/posts/1/replies']) {
      const r = await a.api.call('GET', `${path}?${q}`);
      expect([200, 400], `${path}?${q.slice(0, 80)}`).toContain(r.status);
    }
    for (const path of ['/', '/notifications', '/u/ana', '/p/1']) expect(await visit(a.page, `${path}?${q}`), `${path}?${q.slice(0, 80)}`).toBeLessThan(500);
  }
});
