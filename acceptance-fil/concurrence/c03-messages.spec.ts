import { test, expect } from '../lib/fixtures';
import { ids } from '../lib/app';
import type { ApiPost } from '../lib/api';

test('C3-01 N messages publiés en même temps sont tous comptés et tous dans le fil', async ({ account }) => {
  const a = await account();
  const posts = await Promise.all(Array.from({ length: 30 }, (_, i) => a.api.publish(`m${i}`)));
  expect(new Set(ids(posts)).size, 'identifiants distincts').toBe(30);
  expect((await a.api.me()).post_count).toBe(30);
  for (const path of ['/api/feed', `/api/users/${a.handle}/posts`]) {
    const seen = ids((await a.api.all<ApiPost>(path, 7)).flat());
    expect([...seen].sort(), path).toEqual(ids(posts).sort());
  }
});

test('C3-02 N réponses simultanées sont toutes comptées et toutes notifiées', async ({ account, crowd }) => {
  const a = await account();
  const root = await a.api.publish('sujet');
  const replies = await Promise.all(crowd.map((m) => m.api.publish('réponse', root.id)));
  expect((await a.api.post(root.id)).reply_count).toBe(crowd.length);
  expect((await a.api.me()).unread_count).toBe(crowd.length);
  // Une moitié se retire pendant que d'autres répondent encore.
  await Promise.all(crowd.map((m, i) => (i % 2 ? m.api.remove(replies[i].id) : m.api.publish('encore', root.id))));
  expect((await a.api.post(root.id)).reply_count).toBe(crowd.length);
  expect((await a.api.me()).unread_count).toBe(crowd.length);
});

test('C3-03 Supprimer N fois en même temps ne compte qu\'une fois', async ({ account }) => {
  const a = await account();
  const root = await a.api.publish('sujet');
  const keep = await a.api.publish('reste', root.id);
  const gone = await a.api.publish('part', root.id);
  const res = await Promise.all(Array.from({ length: 10 }, () => a.api.call('DELETE', `/api/posts/${gone.id}`)));
  for (const r of res) expect([204, 404]).toContain(r.status);
  expect((await a.api.me()).post_count).toBe(2);
  expect((await a.api.post(root.id)).reply_count).toBe(1);
  expect((await a.api.post(keep.id)).id).toBe(keep.id);
});

test('C3-04 Aimer un message pendant sa suppression ne laisse aucune notification', async ({ account, crowd }) => {
  const a = await account();
  for (let round = 0; round < 3; round++) {
    const post = await a.api.publish('éphémère');
    const [removed, ...likes] = await Promise.all([a.api.call('DELETE', `/api/posts/${post.id}`), ...crowd.map((m) => m.api.call('PUT', `/api/posts/${post.id}/like`))]);
    expect(removed.status).toBe(204);
    for (const r of likes) expect([200, 404]).toContain(r.status);
    expect((await a.api.call('GET', `/api/posts/${post.id}`)).status).toBe(404);
    expect(await a.api.notifications()).toEqual([]);
    expect(await a.api.me()).toMatchObject({ unread_count: 0, post_count: 0 });
  }
});
