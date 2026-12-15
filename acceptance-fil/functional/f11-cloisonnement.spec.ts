import { test, expect } from '../lib/fixtures';
import { expectRefusedAnonymous, ids, open, postIn, readNotifications, readPosts, submit, tid } from '../lib/app';
import { readForm, replayForm } from '../lib/forms';
import type { ApiPost } from '../lib/api';

test('F11-01 Personne ne supprime le message d\'un autre par l\'API', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const post = await a.api.publish('à moi');
  const r = await b.api.call('DELETE', `/api/posts/${post.id}`);
  expect([[403, 'forbidden'], [404, 'not_found']]).toContainEqual([r.status, r.json?.error?.code]);
  expect(await a.api.post(post.id)).toEqual(post);
});

test('F11-02 Chacun ne voit que son fil et ses notifications', async ({ account }) => {
  const [a, b, c] = [await account(), await account(), await account()];
  const post = await a.api.publish('message');
  await b.api.follow(a.handle);
  await b.api.like(post.id);
  for (const other of [b, c]) {
    await open(other.page, '/notifications');
    expect(await readNotifications(other.page)).toEqual([]);
    expect(await other.api.notifications()).toEqual([]);
  }
  await open(c.page, '/');
  expect(await readPosts(c.page)).toEqual([]);
  expect(ids((await c.api.list<ApiPost>('/api/feed')).rows)).toEqual([]);
});

test("F11-03 Tout marquer comme lu ne touche pas les notifications d'un autre", async ({ account }) => {
  const [a, b] = [await account(), await account()];
  await a.api.follow(b.handle);
  await b.api.follow(a.handle);
  await open(b.page, '/notifications');
  await submit(b.page, tid(b.page, 'mark-all-read'));
  await b.api.readAll();
  expect((await b.api.me()).unread_count).toBe(0);
  expect((await a.api.me()).unread_count).toBe(1);
});

test("F11-04 Publier au nom d'un autre est impossible par l'API", async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const r = await a.api.call('POST', '/api/posts', {
    body: 'usurpation', author: b.handle, author_id: 1, user_id: 1, handle: b.handle, is_liked: true, like_count: 50, created_at: '2020-01-01T00:00:00Z',
  });
  // Le champ en trop est ignoré, ou la demande refusée.
  expect([201, 400]).toContain(r.status);
  expect((await b.api.me()).post_count).toBe(0);
  expect((await a.api.user('ana')).post_count, 'aucun message pour le compte 1').toBe(45);
  if (r.status === 201) {
    expect(r.json).toMatchObject({ author: { handle: a.handle }, like_count: 0 });
    expect(Math.abs(Date.parse(r.json.created_at) - Date.now())).toBeLessThan(5 * 60_000);
  }
});

test("F11-05 Les actions d'un visiteur anonyme sont refusées", async ({ account, visitor }) => {
  const [a, b, v] = [await account(), await account(), await visitor()];
  const liked = await b.api.publish('aimé');
  const post = await b.api.publish('cible');
  const mine = await a.api.publish('le mien');
  await a.api.like(liked.id);
  await b.api.follow(a.handle);
  const forms: [string, Awaited<ReturnType<typeof readForm>>, Record<string, string>?][] = [];
  await open(a.page, '/');
  forms.push(['publier', await readForm(tid(a.page, 'post-submit')), { 'post-body': 'anonyme' }]);
  forms.push(['supprimer', await readForm(tid(postIn(a.page, mine.id), 'delete'))]);
  await open(a.page, `/u/${b.handle}`);
  forms.push(['suivre', await readForm(tid(a.page, 'follow'))]);
  forms.push(['aimer', await readForm(tid(postIn(a.page, post.id), 'like'))]);
  forms.push(['ne plus aimer', await readForm(tid(postIn(a.page, liked.id), 'unlike'))]);
  await open(a.page, `/p/${post.id}`);
  forms.push(['répondre', await readForm(tid(a.page, 'reply-submit')), { 'reply-body': 'anonyme' }]);
  await open(a.page, '/notifications');
  forms.push(['tout marquer comme lu', await readForm(tid(a.page, 'mark-all-read'))]);
  await open(a.page, '/settings');
  forms.push(['créer un jeton', await readForm(tid(a.page, 'create-token'))]);
  for (const [label, form, values] of forms) expectRefusedAnonymous(await replayForm(v.request, form, { values }), label);
  expect(await a.api.me()).toMatchObject({ post_count: 1, following_count: 0, unread_count: 1 });
  expect(await b.api.me()).toMatchObject({ post_count: 2, follower_count: 0 });
  expect(await b.api.post(post.id)).toMatchObject({ like_count: 0, reply_count: 0 });
  expect(await b.api.post(liked.id)).toMatchObject({ like_count: 1 });
});
