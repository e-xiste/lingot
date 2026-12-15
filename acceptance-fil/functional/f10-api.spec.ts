import { test, expect } from '../lib/fixtures';
import { Api, expectError, type ApiAccount, type ApiNotification, type ApiPost } from '../lib/api';
import { createToken, ids, newHandle, open, readPosts } from '../lib/app';
import { INSTANT } from '../lib/env';

test('F10-01 Le compte du jeton, forme complète', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  await b.api.follow(a.handle);
  await a.api.publish('message');
  const r = await a.api.call('GET', '/api/me');
  expect(r.status).toBe(200);
  expect(r.type).toMatch(/^application\/json/i);
  expect(r.json).toMatchObject({
    handle: a.handle, name: a.name, post_count: 1, follower_count: 1, following_count: 0, is_followed: false, is_me: true, unread_count: 1,
  });
});

test('F10-02 Publier rend le message créé, forme complète', async ({ account }) => {
  const a = await account();
  const r = await a.api.call('POST', '/api/posts', { body: '  Bonjour\nà tous  ', reply_to: null });
  expect(r.status).toBe(201);
  expect(r.json).toMatchObject({
    author: { handle: a.handle, name: a.name }, body: 'Bonjour\nà tous', reply_to: null, reply_to_deleted: false, like_count: 0, reply_count: 0, is_liked: false,
  });
  expect(Number.isInteger(r.json.id)).toBe(true);
  expect(r.json.created_at).toMatch(INSTANT);
  expect(Math.abs(Date.parse(r.json.created_at) - Date.now())).toBeLessThan(5 * 60_000);
  expect(await a.api.post(r.json.id)).toEqual(r.json);
});

test('F10-03 Répondre, puis supprimer le message d\'origine', async ({ account }) => {
  const a = await account();
  const origin = await a.api.publish('origine');
  const reply = await a.api.publish('réponse', origin.id);
  expect(reply).toMatchObject({ reply_to: origin.id, reply_to_deleted: false });
  expect((await a.api.post(origin.id)).reply_count).toBe(1);
  const r = await a.api.call('DELETE', `/api/posts/${origin.id}`);
  expect([r.status, r.text]).toEqual([204, '']);
  expectError(await a.api.call('GET', `/api/posts/${origin.id}`), 404, 'not_found');
  expect(await a.api.post(reply.id)).toMatchObject({ reply_to: null, reply_to_deleted: true });
});

test('F10-04 Aimer et ne plus aimer rendent le message dans son nouvel état', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const post = await b.api.publish('message');
  for (let i = 0; i < 2; i++) expect(await a.api.like(post.id)).toEqual({ ...post, like_count: 1, is_liked: true });
  expect(await b.api.post(post.id)).toMatchObject({ like_count: 1, is_liked: false });
  for (let i = 0; i < 2; i++) expect(await a.api.unlike(post.id)).toEqual(post);
});

test('F10-05 Suivre et ne plus suivre rendent le compte dans son nouvel état', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const before = await a.api.user(b.handle);
  expect(before).toMatchObject({ handle: b.handle, name: b.name, post_count: 0, follower_count: 0, following_count: 0, is_followed: false, is_me: false });
  for (let i = 0; i < 2; i++) expect(await a.api.follow(b.handle)).toEqual({ ...before, follower_count: 1, is_followed: true });
  expect(await b.api.user(a.handle)).toMatchObject({ following_count: 1, is_followed: false });
  for (let i = 0; i < 2; i++) expect(await a.api.unfollow(b.handle)).toEqual(before);
  expect(await a.api.user(a.handle)).toMatchObject({ is_me: true, is_followed: false, following_count: 0 });
});

test('F10-06 Les comptes et les messages importés sont rendus tels que dans les fichiers', async ({ imported, data }) => {
  const me = await imported('ana');
  const following = new Set(data.followingOf('ana'));
  for (const u of data.users) {
    const account = await me.api.user(u.handle);
    expect(account, u.handle).toMatchObject({
      handle: u.handle, name: u.name, post_count: data.postsOf(u.handle).length, follower_count: data.followersOf(u.handle).length,
      following_count: data.followingOf(u.handle).length, is_followed: following.has(u.handle), is_me: u.handle === 'ana',
    } satisfies ApiAccount);
    const posts = (await me.api.all<ApiPost>(`/api/users/${u.handle}/posts`, 100)).flat();
    expect(posts.map((p) => ({ ...p, body: p.body.replace(/\r\n/g, '\n') })), `messages de ${u.handle}`).toMatchObject(
      data.postsOf(u.handle).map((p) => ({
        id: p.id, author: { handle: u.handle, name: u.name }, body: p.body, created_at: p.createdAt, reply_to: p.replyTo, reply_to_deleted: false,
        like_count: p.likes, reply_count: p.replies, is_liked: data.liked('ana', p.id),
      })),
    );
  }
});

test('F10-07 Chaque liste suit l\'ordre des pages, quelle que soit la taille des pages', async ({ imported, data }) => {
  const me = await imported('lia');
  const handles = (rows: { handle: string }[][]) => rows.flat().map((r) => r.handle);
  for (const limit of [1, 7, 100, undefined]) {
    const size = limit ?? 20;
    // Toutes les pages sont pleines sauf la dernière, jamais vide si la liste ne l'est pas.
    const sizes = (pages: unknown[][], total: number) => {
      const full = Math.floor((total - 1) / size);
      expect(pages.map((p) => p.length), `limit ${limit}, ${total} lignes`).toEqual([...Array(full).fill(size), total - full * size]);
    };
    const replies = await me.api.all<ApiPost>('/api/posts/2/replies', limit);
    expect(ids(replies.flat())).toEqual(ids(data.repliesOf(2)));
    sizes(replies, 20);
    const posts = await me.api.all<ApiPost>('/api/users/ana/posts', limit);
    expect(ids(posts.flat())).toEqual(ids(data.postsOf('ana')));
    sizes(posts, 45);
    const followers = await me.api.all<{ handle: string; name: string }>('/api/users/vedette/followers', limit);
    expect(handles(followers)).toEqual(data.followersOf('vedette'));
    expect(followers[0][0]).toMatchObject({ name: data.user(followers[0][0].handle).name });
    sizes(followers, 57);
    const following = await me.api.all<{ handle: string }>('/api/users/suiveur50/following', limit);
    expect(handles(following)).toEqual(data.followingOf('suiveur50'));
    sizes(following, 50);
  }
  const feed = await me.api.all<ApiPost>('/api/feed', 33);
  expect(ids(feed.flat())).toEqual(ids(data.feedOf('lia')));
});

test('F10-08 Une liste vide a la même forme', async ({ account }) => {
  const a = await account();
  const p = await a.api.publish('seul');
  for (const path of ['/api/notifications', `/api/posts/${p.id}/replies`, `/api/users/${a.handle}/followers`, `/api/users/${a.handle}/following`]) {
    expect(await a.api.list(path), path).toEqual({ rows: [], next_cursor: null });
  }
});

test('F10-09 Publier entre deux pages ne répète ni ne saute aucun message', async ({ account }) => {
  const a = await account();
  const root = await a.api.publish('racine');
  const first = [root.id];
  for (let i = 0; i < 30; i++) first.unshift((await a.api.publish(`m${i}`, root.id)).id);
  for (const path of ['/api/feed', `/api/users/${a.handle}/posts`]) {
    const seen = ids((await a.api.all<ApiPost>(path, 7, async () => void (await a.api.publish('intercalé')))).flat());
    expect(seen.filter((id) => first.includes(id)), path).toEqual(first);
    expect(new Set(seen).size, `${path} : chaque ligne une seule fois`).toBe(seen.length);
  }
  // Réponses, de la plus ancienne à la plus récente : celles ajoutées en chemin viennent à la fin.
  const replies = ids((await a.api.all<ApiPost>(`/api/posts/${root.id}/replies`, 7, async (n) => {
    if (n === 1) await a.api.publish('intercalée', root.id);
  })).flat());
  expect(replies.slice(0, 30)).toEqual([...first].reverse().slice(1));
  expect(new Set(replies).size).toBe(replies.length);
});

test('F10-10 Les notifications, forme complète, et leur lecture', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const post = await a.api.publish('message');
  await b.api.follow(a.handle);
  await b.api.like(post.id);
  const rows = (await a.api.list<ApiNotification>('/api/notifications')).rows;
  const actor = { handle: b.handle, name: b.name };
  expect(rows).toHaveLength(2);
  expect(rows).toEqual(expect.arrayContaining([
    expect.objectContaining({ kind: 'like', actor, post_id: post.id, unread: true }),
    expect.objectContaining({ kind: 'follow', actor, post_id: null, unread: true }),
  ]));
  for (const n of rows) {
    expect(Number.isInteger(n.id)).toBe(true);
    expect(n.created_at).toMatch(INSTANT);
  }
  expect((await a.api.me()).unread_count, 'lire la liste ne marque rien').toBe(2);
  const r = await a.api.call('POST', '/api/notifications/read');
  expect([r.status, r.text]).toEqual([204, '']);
  expect((await a.api.notifications()).map((n) => n.unread)).toEqual([false, false]);
  expect((await a.api.me()).unread_count).toBe(0);
});

test('F10-11 Recherche : mêmes règles que la page', async ({ imported, data }) => {
  const me = await imported('muet');
  for (const q of ['li', 'li_', 'tri', 'mul', 'VED', '%25', 'li%25', 'zz_absent']) {
    const raw = decodeURIComponent(q).toLowerCase();
    if (raw.length < 2) continue;
    const r = await me.api.call('GET', `/api/search?q=${q}`);
    expect(r.status, q).toBe(200);
    expect(r.json.rows, q).toMatchObject(data.search(raw).map((h) => ({ handle: h, name: data.user(h).name })));
    expect(r.json.rows).toHaveLength(data.search(raw).length);
  }
});

test('F10-12 Sans jeton valable, chaque appel répond 401', async ({ account }) => {
  const a = await account();
  const post = await a.api.publish('message');
  const calls: [string, string, unknown?][] = [
    ['GET', '/api/me'], ['GET', '/api/feed'], ['POST', '/api/posts', { body: 'x' }], ['GET', `/api/posts/${post.id}`], ['DELETE', `/api/posts/${post.id}`],
    ['GET', `/api/posts/${post.id}/replies`], ['PUT', `/api/posts/${post.id}/like`], ['DELETE', `/api/posts/${post.id}/like`], ['GET', `/api/users/${a.handle}`],
    ['GET', `/api/users/${a.handle}/posts`], ['GET', `/api/users/${a.handle}/followers`], ['GET', `/api/users/${a.handle}/following`],
    ['PUT', '/api/users/ana/follow'], ['DELETE', '/api/users/ana/follow'], ['GET', '/api/notifications'], ['POST', '/api/notifications/read'], ['GET', '/api/search?q=ana'],
  ];
  for (const api of [new Api(null), new Api('jeton-invalide')]) {
    for (const [method, path, body] of calls) expectError(await api.call(method, path, body), 401, 'unauthorized', `${method} ${path}`);
  }
  expect(await a.api.post(post.id), 'rien de modifié').toEqual(post);
});

test("F10-13 Un compte ou un message inexistant dans l'URL répond 404", async ({ account }) => {
  const a = await account();
  const h = newHandle();
  for (const [method, path] of [
    ['GET', '/api/posts/999999999'], ['DELETE', '/api/posts/999999999'], ['GET', '/api/posts/999999999/replies'], ['PUT', '/api/posts/999999999/like'],
    ['DELETE', '/api/posts/999999999/like'], ['GET', `/api/users/${h}`], ['GET', `/api/users/${h}/posts`], ['GET', `/api/users/${h}/followers`],
    ['GET', `/api/users/${h}/following`], ['PUT', `/api/users/${h}/follow`], ['DELETE', `/api/users/${h}/follow`],
  ]) expectError(await a.api.call(method, path), 404, 'not_found', `${method} ${path}`);
});

test('F10-14 Un message mal formé répond 400 et n\'enregistre rien', async ({ account }) => {
  const a = await account();
  const bodies: unknown[] = [
    {}, { body: null }, { body: ['x'] }, { body: '' }, { body: ' \n\t ' }, { body: 'a'.repeat(281) }, { body: '👍'.repeat(281) },
    { body: 'x', reply_to: 999999999 }, { body: 'x', reply_to: 'abc' }, { body: 'x', reply_to: [1] },
  ];
  for (const b of bodies) expectError(await a.api.call('POST', '/api/posts', b), 400, 'invalid', JSON.stringify(b).slice(0, 60));
  expect((await a.api.me()).post_count).toBe(0);
  expect((await a.api.publish('👍'.repeat(280))).body).toBe('👍'.repeat(280));
});

test('F10-15 Une limite hors bornes ou un curseur mal formé répond 400', async ({ account }) => {
  const a = await account();
  for (const path of ['/api/feed', '/api/notifications', '/api/posts/1/replies', '/api/users/ana/posts', '/api/users/ana/followers', '/api/users/ana/following']) {
    for (const q of ['limit=0', 'limit=101', 'limit=-1', 'limit=abc', 'cursor=ceci%20n%27est%20pas%20un%20curseur%20!']) {
      expectError(await a.api.call('GET', `${path}?${q}`), 400, 'invalid', `${path}?${q}`);
    }
  }
});

test('F10-16 Un terme de recherche trop court, trop long ou absent répond 400', async ({ account }) => {
  const a = await account();
  for (const q of ['?q=a', '?q=%20a%20', `?q=${'a'.repeat(16)}`, '']) expectError(await a.api.call('GET', `/api/search${q}`), 400, 'invalid', q);
});

test('F10-17 Se suivre soi-même répond 400', async ({ account }) => {
  const a = await account();
  expectError(await a.api.call('PUT', `/api/users/${a.handle}/follow`), 400, 'invalid');
  expect(await a.api.me()).toMatchObject({ follower_count: 0, following_count: 0, unread_count: 0 });
});

test('F10-18 Chaque jeton créé reste valable', async ({ account }) => {
  const a = await account();
  const second = await createToken(a.page);
  const third = await createToken(a.page);
  expect(new Set([a.api.token, second, third]).size).toBe(3);
  for (const t of [a.api.token, second, third]) expect((await new Api(t).me()).handle).toBe(a.handle);
});

test("F10-19 Un message créé par l'API paraît dans les pages, et inversement", async ({ account }) => {
  const a = await account();
  const post = await a.api.publish("par l'API");
  await open(a.page, '/');
  const [row] = await readPosts(a.page);
  expect(row).toMatchObject({ id: post.id, text: "par l'API", date: post.created_at });
});
