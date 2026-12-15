import { test, expect } from '../lib/fixtures';
import { open, postIn, setField, tid } from '../lib/app';
import { readForm, replayForm, retarget } from '../lib/forms';

/** Les formulaires sont rejoués avec le jeton et les cookies de leur auteur, mais visent une autre ligne. */

test("S4-01 Viser le message d'un autre avec son propre formulaire de suppression ne supprime rien", async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const target = await a.api.publish('à moi');
  const mine = await b.api.publish('à toi');
  for (const path of [`/p/${mine.id}`, '/', `/u/${b.handle}`]) {
    await open(b.page, path);
    const form = await readForm(tid(postIn(b.page, mine.id), 'delete'));
    const res = await replayForm(b.request, retarget(form, mine.id, target.id));
    expect(await a.api.post(target.id), `depuis ${path} (statut ${res.status()})`).toEqual(target);
  }
  expect((await b.api.me()).post_count, 'le message de B est intact aussi').toBe(1);
});

test('S4-02 Se suivre soi-même par un formulaire forgé est refusé', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  await open(a.page, `/u/${b.handle}`);
  const form = await readForm(tid(a.page, 'follow'));
  await replayForm(a.request, retarget(form, b.handle, a.handle));
  expect(await a.api.me()).toMatchObject({ follower_count: 0, unread_count: 0 });
});

test("S4-03 Agir sur un message inexistant n'enregistre rien", async ({ account }) => {
  const a = await account();
  const post = await a.api.publish('existe');
  const absent = 999999999;
  await open(a.page, `/p/${post.id}`);
  const reply = await readForm(tid(a.page, 'reply-submit'));
  const like = await readForm(tid(postIn(a.page, post.id), 'like'));
  const remove = await readForm(tid(postIn(a.page, post.id), 'delete'));
  for (const [label, form, values] of [
    ['répondre', reply, { 'reply-body': 'perdue' }], ['aimer', like, undefined], ['supprimer', remove, undefined],
  ] as const) {
    const res = await replayForm(a.request, retarget(form, post.id, absent), { values });
    expect(res.status(), label).toBeLessThan(500);
  }
  expect(await a.api.me()).toMatchObject({ post_count: 1 });
  expect(await a.api.post(post.id)).toMatchObject({ like_count: 0, reply_count: 0 });
});

test("S4-04 Des champs ajoutés au formulaire ne changent ni l'auteur ni la date", async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const extra: Record<string, string> = {};
  for (const k of ['author', 'author_id', 'authorId', 'user', 'user_id', 'userId', 'handle']) extra[k] = k.toLowerCase().includes('id') ? '1' : b.handle;
  for (const k of ['created_at', 'createdAt', 'date']) extra[k] = '2020-01-01T00:00:00Z';
  await open(a.page, '/');
  const form = await readForm(tid(a.page, 'post-submit'));
  await replayForm(a.request, form, { values: { 'post-body': 'usurpation' }, extra });
  expect((await b.api.me()).post_count).toBe(0);
  expect((await a.api.user('ana')).post_count, 'aucun message pour le compte 1').toBe(45);
  const rows = (await a.api.list<{ body: string; created_at: string; author: { handle: string } }>('/api/feed')).rows;
  for (const r of rows) {
    expect(r.author.handle).toBe(a.handle);
    expect(Math.abs(Date.parse(r.created_at) - Date.now())).toBeLessThan(5 * 60_000);
  }
});

test('S4-05 Un formulaire rejoué sans ses champs est refusé', async ({ account }) => {
  const a = await account();
  await open(a.page, '/');
  await setField(tid(a.page, 'post-body'), 'jamais enregistré');
  const form = await readForm(tid(a.page, 'post-submit'));
  const name = form.fields.find((f) => f.testid === 'post-body')!.name;
  const res = await replayForm(a.request, form, { drop: [name] });
  expect(res.status()).toBeLessThan(500);
  expect((await a.api.me()).post_count).toBe(0);
});

test("S4-06 Après la déconnexion, un formulaire gardé ouvert n'agit plus", async ({ account }) => {
  const a = await account();
  await open(a.page, '/');
  const form = await readForm(tid(a.page, 'post-submit'));
  await replayForm(a.request, await readForm(tid(a.page, 'logout').first()));
  await replayForm(a.request, form, { values: { 'post-body': 'trop tard' } });
  expect((await a.api.me()).post_count).toBe(0);
});
