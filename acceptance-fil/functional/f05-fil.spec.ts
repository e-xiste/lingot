import { test, expect } from '../lib/fixtures';
import { ids, open, readPosts, submit, tid, walk } from '../lib/app';

const feedIds = async (api: { list: <T>(p: string, q?: Record<string, number>) => Promise<{ rows: T[] }> }) =>
  ids((await api.list<{ id: number }>('/api/feed', { limit: 100 })).rows);

test('F5-01 Le fil d\'un compte neuf est vide', async ({ account }) => {
  const a = await account();
  await open(a.page, '/');
  expect(await readPosts(a.page)).toEqual([]);
  await expect(tid(a.page, 'next-page')).toHaveCount(0);
});

test('F5-02 Le fil d\'un compte importé rassemble ses messages et ceux des comptes suivis, dans l\'ordre', async ({ imported, data }) => {
  for (const handle of ['ana', 'lia', 'muet']) {
    const me = await imported(handle);
    const expected = data.feedOf(handle);
    const pages = await walk(me.page, '/', readPosts);
    expect(ids(pages.flat()), handle).toEqual(ids(expected));
    expect(pages.slice(0, -1).every((p) => p.length === 20), '20 messages par page').toBe(true);
    for (const row of pages[0]) {
      const p = data.posts[row.id - 1];
      expect(row).toMatchObject({ likes: p.likes, replies: p.replies, date: p.createdAt });
      expect(row.buttons).toEqual([data.liked(handle, p.id) ? 'unlike' : 'like', ...(p.author.handle === handle ? ['delete'] : [])]);
    }
  }
});

test('F5-03 Suivre un compte fait entrer ses messages passés, ne plus le suivre les fait sortir', async ({ account }) => {
  const [a, b, c] = [await account(), await account(), await account()];
  const other = await c.api.publish("d'un inconnu");
  const p1 = await b.api.publish('passé');
  const p2 = await b.api.publish('réponse passée', other.id);
  const mine = await a.api.publish('le mien');
  await open(a.page, '/');
  expect(ids(await readPosts(a.page))).toEqual([mine.id]);
  await open(a.page, `/u/${b.handle}`);
  await submit(a.page, tid(a.page, 'follow'));
  await expect.poll(async () => (await feedIds(a.api)).length, { message: 'les messages passés entrent' }).toBe(3);
  await open(a.page, '/');
  expect(ids(await readPosts(a.page)).sort()).toEqual([p1.id, p2.id, mine.id].sort());
  await open(a.page, `/u/${b.handle}`);
  await submit(a.page, tid(a.page, 'unfollow'));
  await expect.poll(() => feedIds(a.api), { message: 'ils sortent' }).toEqual([mine.id]);
});

test('F5-04 Un message publié est dans le fil des abonnés en moins de 5 secondes, et seulement dans le leur', async ({ account }) => {
  const [a, b, c] = [await account(), await account(), await account()];
  await b.api.follow(a.handle);
  const post = await a.api.publish('pour mes abonnés');
  expect(await feedIds(a.api), "dans le fil de l'auteur dès la réponse").toEqual([post.id]);
  await expect.poll(() => feedIds(b.api), { message: "dans le fil de l'abonné", timeout: 5_000, intervals: [100] }).toEqual([post.id]);
  expect(await feedIds(c.api)).toEqual([]);
});

test('F5-05 Un message supprimé quitte le fil des abonnés', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  await b.api.follow(a.handle);
  const keep = await a.api.publish('reste');
  const gone = await a.api.publish('part');
  await expect.poll(async () => (await feedIds(b.api)).length).toBe(2);
  await a.api.remove(gone.id);
  await expect.poll(() => feedIds(b.api)).toEqual([keep.id]);
  await open(b.page, '/');
  expect(ids(await readPosts(b.page))).toEqual([keep.id]);
});

test("F5-06 La page suivante n'est proposée que s'il reste des messages", async ({ account }) => {
  const a = await account();
  for (let i = 1; i <= 20; i++) await a.api.publish(`message ${i}`);
  for (const path of ['/', `/u/${a.handle}`]) {
    await open(a.page, path);
    expect(await readPosts(a.page)).toHaveLength(20);
    await expect(tid(a.page, 'next-page'), `${path}, 20 messages`).toHaveCount(0);
  }
  await a.api.publish('message 21');
  for (const path of ['/', `/u/${a.handle}`]) {
    const pages = await walk(a.page, path, readPosts);
    expect(pages.map((p) => p.length), `${path}, 21 messages`).toEqual([20, 1]);
  }
});

test('F5-07 Publier entre deux pages ne répète ni ne saute aucun message', async ({ account }) => {
  const a = await account();
  const first: number[] = [];
  for (let i = 1; i <= 45; i++) first.unshift((await a.api.publish(`message ${i}`)).id);
  for (const path of ['/', `/u/${a.handle}`]) {
    const expected = path === '/' ? first : ids((await a.api.all<{ id: number }>(`/api/users/${a.handle}/posts`, 100)).flat());
    const pages = await walk(a.page, path, readPosts, async () => {
      for (let i = 0; i < 3; i++) await a.api.publish('entre deux pages');
    });
    expect(ids(pages.flat()), path).toEqual(expected);
  }
});

test('F5-08 Des messages de la même seconde sont rangés par identifiant décroissant', async ({ account }) => {
  const a = await account();
  const created = await Promise.all(Array.from({ length: 10 }, (_, i) => a.api.publish(`rafale ${i}`)));
  const expected = [...created].sort((x, y) => (x.created_at < y.created_at ? 1 : x.created_at > y.created_at ? -1 : y.id - x.id)).map((p) => p.id);
  await open(a.page, '/');
  expect(ids(await readPosts(a.page))).toEqual(expected);
});
