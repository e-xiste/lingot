import { test, expect } from '../lib/fixtures';

test('C4-01 Le nombre de non lues s\'accorde avec la liste quand on lit pendant que les notifications arrivent', async ({ account, crowd }) => {
  const a = await account();
  const post = await a.api.publish('sujet');
  for (let round = 0; round < 3; round++) {
    await Promise.all([
      ...crowd.map((m) => (round % 2 ? m.api.unlike(post.id) : m.api.like(post.id))),
      ...Array.from({ length: 4 }, () => a.api.readAll()),
    ]);
    const list = await a.api.notifications();
    expect(list).toHaveLength(round % 2 ? 0 : crowd.length);
    expect((await a.api.me()).unread_count).toBe(list.filter((n) => n.unread).length);
  }
  await a.api.readAll();
  expect((await a.api.me()).unread_count).toBe(0);
});

test('C4-02 Des actions de genres différents, en même temps, laissent chaque compteur exact', async ({ account, crowd }) => {
  const a = await account();
  const post = await a.api.publish('sujet');
  await Promise.all(crowd.flatMap((m) => [m.api.like(post.id), m.api.follow(a.handle), m.api.publish('réponse', post.id), a.api.publish('un de plus')]));
  const n = crowd.length;
  expect(await a.api.me()).toMatchObject({ post_count: n + 1, follower_count: n, following_count: 0, unread_count: 3 * n });
  expect(await a.api.post(post.id)).toMatchObject({ like_count: n, reply_count: n });
  const list = await a.api.notifications();
  expect(['like', 'follow', 'reply'].map((k) => list.filter((x) => x.kind === k).length)).toEqual([n, n, n]);
});
