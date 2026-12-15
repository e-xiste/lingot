import { test, expect } from '../lib/fixtures';
import { countOf, open, readNotifications, submit, tid, walk } from '../lib/app';
import { readForm, replayForm } from '../lib/forms';

test('F8-01 Un abonnement, un « j\'aime » et une réponse notifient le bon compte', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const post = await a.api.publish('message');
  await b.api.follow(a.handle);
  await b.api.like(post.id);
  const reply = await b.api.publish('réponse', post.id);
  await open(a.page, '/notifications');
  const rows = await readNotifications(a.page);
  expect(rows).toHaveLength(3);
  expect(rows).toEqual(expect.arrayContaining([
    { kind: 'follow', actor: b.handle, unread: 'true', post: null },
    { kind: 'like', actor: b.handle, unread: 'true', post: post.id },
    { kind: 'reply', actor: b.handle, unread: 'true', post: reply.id },
  ]));
  expect(await countOf(a.page, 'unread-count')).toBe(3);
  await open(b.page, '/notifications');
  expect(await readNotifications(b.page)).toEqual([]);
});

test('F8-02 Ses propres actes ne notifient pas', async ({ account }) => {
  const a = await account();
  const post = await a.api.publish('seul');
  await a.api.like(post.id);
  await a.api.publish('je me réponds', post.id);
  await open(a.page, '/notifications');
  expect(await readNotifications(a.page)).toEqual([]);
  expect(await countOf(a.page, 'unread-count')).toBe(0);
});

test('F8-03 Refaire la même action ne notifie pas deux fois', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const post = await a.api.publish('message');
  for (let i = 0; i < 3; i++) {
    await b.api.follow(a.handle);
    await b.api.like(post.id);
  }
  expect((await a.api.notifications()).map((n) => n.kind).sort()).toEqual(['follow', 'like']);
  expect((await a.api.me()).unread_count).toBe(2);
});

test('F8-04 Ne plus suivre ou ne plus aimer retire la notification non lue', async ({ account }) => {
  const [a, b, c] = [await account(), await account(), await account()];
  const post = await a.api.publish('message');
  for (const x of [b, c]) {
    await x.api.follow(a.handle);
    await x.api.like(post.id);
  }
  await b.api.unlike(post.id);
  expect((await a.api.me()).unread_count).toBe(3);
  await b.api.unfollow(a.handle);
  await open(a.page, '/notifications');
  expect((await readNotifications(a.page)).map((n) => `${n.kind} ${n.actor}`).sort()).toEqual([`follow ${c.handle}`, `like ${c.handle}`]);
  expect(await countOf(a.page, 'unread-count')).toBe(2);
});

test('F8-05 Ne plus suivre ou ne plus aimer retire aussi la notification déjà lue', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const post = await a.api.publish('message');
  await b.api.follow(a.handle);
  await b.api.like(post.id);
  await a.api.readAll();
  await b.api.unfollow(a.handle);
  await b.api.unlike(post.id);
  await open(a.page, '/notifications');
  expect(await readNotifications(a.page)).toEqual([]);
  expect(await countOf(a.page, 'unread-count')).toBe(0);
});

test('F8-06 Suivre ou aimer de nouveau notifie de nouveau, non lu', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const post = await a.api.publish('message');
  await b.api.follow(a.handle);
  await b.api.like(post.id);
  await a.api.readAll();
  await b.api.unfollow(a.handle);
  await b.api.unlike(post.id);
  await b.api.follow(a.handle);
  await b.api.like(post.id);
  const list = await a.api.notifications();
  expect(list.map((n) => [n.kind, n.unread]).sort()).toEqual([['follow', true], ['like', true]]);
  expect((await a.api.me()).unread_count).toBe(2);
});

test('F8-07 Supprimer un message retire les notifications qui le citent, et elles seules', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const p1 = await a.api.publish('aimé puis supprimé');
  const p2 = await a.api.publish('reste');
  await b.api.like(p1.id);
  await b.api.like(p2.id);
  const r1 = await b.api.publish('réponse à un message supprimé ensuite', p1.id);
  const r2 = await b.api.publish('réponse supprimée ensuite', p2.id);
  expect((await a.api.me()).unread_count).toBe(4);
  await b.api.remove(r2.id);
  expect((await a.api.me()).unread_count).toBe(3);
  await a.api.remove(p1.id);
  await open(a.page, '/notifications');
  // La réponse à p1 existe encore : sa notification cite la réponse, pas p1.
  expect((await readNotifications(a.page)).map((n) => `${n.kind} ${n.post}`).sort()).toEqual([`like ${p2.id}`, `reply ${r1.id}`]);
  expect(await countOf(a.page, 'unread-count')).toBe(2);
});

test('F8-08 Lire la liste ne marque rien ; « tout marquer comme lu » marque tout', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  // 25 notifications : plus d'une page.
  for (let i = 0; i < 25; i++) await b.api.like((await a.api.publish(`m${i}`)).id);
  const unread = (await walk(a.page, '/notifications', readNotifications)).flat();
  expect(unread.map((n) => n.unread)).toEqual(Array(25).fill('true'));
  await open(a.page, '/');
  expect(await countOf(a.page, 'unread-count')).toBe(25);
  await open(a.page, '/notifications');
  await submit(a.page, tid(a.page, 'mark-all-read'));
  expect(await countOf(a.page, 'unread-count'), 'la page affichée montre le nouvel état').toBe(0);
  const read = (await walk(a.page, '/notifications', readNotifications)).flat();
  expect(read.map((n) => n.unread)).toEqual(Array(25).fill('false'));
  // Une notification née ensuite est non lue, les autres le restent.
  await b.api.follow(a.handle);
  await open(a.page, '/notifications');
  expect((await readNotifications(a.page)).map((n) => n.unread).slice(0, 2)).toEqual(['true', 'false']);
  expect(await countOf(a.page, 'unread-count')).toBe(1);
});

test('F8-09 Les notifications vont de la plus récente à la plus ancienne, 20 par page', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const posts: number[] = [];
  for (let i = 0; i < 20; i++) posts.push((await a.api.publish(`m${i}`)).id);
  for (const id of posts) await b.api.like(id);
  let pages = await walk(a.page, '/notifications', readNotifications);
  expect(pages.map((p) => p.length), '20 notifications : une page').toEqual([20]);
  expect(pages.flat().map((n) => n.post)).toEqual([...posts].reverse());
  await b.api.follow(a.handle);
  pages = await walk(a.page, '/notifications', readNotifications);
  expect(pages.map((p) => p.length)).toEqual([20, 1]);
  expect(pages.flat().map((n) => n.post)).toEqual([null, ...[...posts].reverse()]);
});

test("F8-10 Répondre à une réponse ne notifie que l'auteur de celle-ci", async ({ account }) => {
  const [a, b, c] = [await account(), await account(), await account()];
  const root = await a.api.publish('racine');
  const r = await b.api.publish('réponse', root.id);
  const rr = await c.api.publish('réponse à la réponse', r.id);
  expect((await b.api.notifications()).map((n) => [n.kind, n.post_id, n.actor.handle])).toEqual([['reply', rr.id, c.handle]]);
  expect((await a.api.notifications()).map((n) => [n.kind, n.post_id, n.actor.handle])).toEqual([['reply', r.id, b.handle]]);
});

test('F8-11 Les notifications naissent aussi des formulaires', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const post = await a.api.publish('message');
  await open(b.page, `/u/${a.handle}`);
  await submit(b.page, tid(b.page, 'follow'));
  await open(b.page, `/p/${post.id}`);
  const like = await readForm(tid(tid(b.page, 'post-detail'), 'like'));
  await replayForm(b.request, like);
  await replayForm(b.request, like);
  const reply = await readForm(tid(b.page, 'reply-submit'));
  await replayForm(b.request, reply, { values: { 'reply-body': 'réponse' } });
  expect((await a.api.notifications()).map((n) => n.kind).sort()).toEqual(['follow', 'like', 'reply']);
  expect((await a.api.me()).unread_count).toBe(3);
});

test("F8-12 L'import ne crée aucune notification", async ({ imported }) => {
  for (const handle of ['vedette', 'sujet', 'cinquante']) {
    const me = await imported(handle);
    await open(me.page, '/notifications');
    expect(await readNotifications(me.page)).toEqual([]);
    expect(await countOf(me.page, 'unread-count')).toBe(0);
  }
});
