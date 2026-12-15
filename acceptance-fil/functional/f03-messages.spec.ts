import { test, expect } from '../lib/fixtures';
import {
  clickNav, expectFormError, expectNoFormError, expectPath, ids, norm, open, pathOf, postIn, profileCounts, publishByForm, readDetail, readPosts,
  setField, submit, tid, visit, walk,
} from '../lib/app';
import { INSTANT } from '../lib/env';

test('F3-01 Publier mène au fil, qui montre le message en tête avec tous ses éléments', async ({ account }) => {
  const a = await account();
  const id = await publishByForm(a.page, 'Bonjour le fil');
  await expectNoFormError(a.page);
  const [row] = await readPosts(a.page);
  expect(row).toMatchObject({
    id, handle: a.handle, href: `/u/${a.handle}`, name: a.name, text: 'Bonjour le fil', dateHref: `/p/${id}`,
    likes: 0, replies: 0, reply: null, buttons: ['like', 'delete'],
  });
  expect(row.date).toMatch(INSTANT);
  expect(Math.abs(Date.parse(row.date!) - Date.now()), 'date de création en UTC').toBeLessThan(5 * 60_000);
  expect((await profileCounts(a.page, a.handle)).posts).toBe(1);
});

test('F3-02 Un message a de 1 à 280 caractères', async ({ account }) => {
  const a = await account();
  for (const [label, bad] of [['vide', ''], ['espaces', ' \t  '], ['saut de ligne', '\n \n'], ['281 caractères', 'a'.repeat(281)]]) {
    await test.step(label, async () => {
      await open(a.page, '/');
      await setField(tid(a.page, 'post-body'), bad);
      await submit(a.page, tid(a.page, 'post-submit'));
      await expectFormError(a.page);
    });
  }
  expect((await profileCounts(a.page, a.handle)).posts, 'rien enregistré').toBe(0);
  for (const good of ['a', '0', 'b'.repeat(280)]) {
    await publishByForm(a.page, good);
    expect((await readPosts(a.page))[0].text).toBe(good);
  }
});

test('F3-03 La longueur se compte en points de code Unicode', async ({ account }) => {
  const a = await account();
  const good = '👍'.repeat(280);
  await publishByForm(a.page, good);
  expect((await readPosts(a.page))[0].text).toBe(good);
  // 141 lettres accentuées décomposées : 282 points de code.
  for (const bad of ['👍'.repeat(281), 'é'.repeat(141)]) {
    await open(a.page, '/');
    await setField(tid(a.page, 'post-body'), bad);
    await submit(a.page, tid(a.page, 'post-submit'));
    await expectFormError(a.page);
  }
  expect((await profileCounts(a.page, a.handle)).posts).toBe(1);
});

test('F3-04 Les blancs de début et de fin sont retirés avant de compter et d\'enregistrer', async ({ account }) => {
  const a = await account();
  const id = await publishByForm(a.page, ` \t\n ${'c'.repeat(280)} \n\t `);
  expect((await a.api.post(id)).body).toBe('c'.repeat(280));
});

test('F3-05 Les sauts de ligne intérieurs sont conservés et visibles', async ({ account }) => {
  const a = await account();
  const text = 'première ligne\ndeuxième ligne\ntroisième';
  const id = await publishByForm(a.page, text);
  expect((await a.api.post(id)).body.replace(/\r\n/g, '\n')).toBe(text);
  expect((await readPosts(a.page))[0].text).toBe(text);
  await open(a.page, `/p/${id}`);
  expect((await readDetail(a.page)).post.text).toBe(text);
});

test("F3-06 Répondre mène à la page du message d'origine, qui montre la réponse", async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const origin = await a.api.publish('origine');
  await open(b.page, `/p/${origin.id}`);
  await setField(tid(b.page, 'reply-body'), 'ma réponse');
  await submit(b.page, tid(b.page, 'reply-submit'));
  await expectPath(b.page, `/p/${origin.id}`);
  const view = await readDetail(b.page);
  expect(view.post).toMatchObject({ id: origin.id, replies: 1, reply: null });
  expect(view.replies).toHaveLength(1);
  const reply = view.replies[0];
  expect(reply).toMatchObject({ handle: b.handle, text: 'ma réponse', reply: { to: String(origin.id), deleted: false }, buttons: ['like', 'delete'] });
  // Une réponse est un message comme un autre : sur le profil, dans le fil, avec sa propre page.
  await open(b.page, `/u/${b.handle}`);
  expect(ids(await readPosts(b.page))).toEqual([reply.id]);
  await open(b.page, '/');
  expect(ids(await readPosts(b.page))).toEqual([reply.id]);
  await open(b.page, `/p/${reply.id}`);
  expect((await readDetail(b.page)).post).toMatchObject({ id: reply.id, reply: { to: String(origin.id), deleted: false } });
});

test('F3-07 Une réponse vide ou trop longue est refusée', async ({ account }) => {
  const a = await account();
  const origin = await a.api.publish('origine');
  for (const bad of ['', '   ', 'r'.repeat(281)]) {
    await open(a.page, `/p/${origin.id}`);
    await setField(tid(a.page, 'reply-body'), bad);
    await submit(a.page, tid(a.page, 'reply-submit'));
    await expectFormError(a.page);
  }
  expect((await a.api.post(origin.id)).reply_count).toBe(0);
  expect((await a.api.me()).post_count).toBe(1);
});

test('F3-08 Le nombre de réponses ne compte que les réponses directes qui existent encore', async ({ account }) => {
  const a = await account();
  const root = await a.api.publish('racine');
  const r1 = await a.api.publish('réponse 1', root.id);
  await a.api.publish('réponse 2', root.id);
  const nested = await a.api.publish('réponse à la réponse', r1.id);
  await open(a.page, `/p/${root.id}`);
  let view = await readDetail(a.page);
  expect(view.post.replies).toBe(2);
  expect(view.replies.map((r) => [r.text, r.replies])).toEqual([['réponse 1', 1], ['réponse 2', 0]]);
  await a.api.remove(r1.id);
  await open(a.page, `/p/${root.id}`);
  view = await readDetail(a.page);
  expect(view.post.replies).toBe(1);
  expect(view.replies.map((r) => r.text)).toEqual(['réponse 2']);
  expect((await a.api.post(nested.id)).reply_to_deleted).toBe(true);
});

test("F3-09 L'auteur supprime son message depuis sa page, et revient à l'accueil", async ({ account }) => {
  const a = await account();
  const keep = await a.api.publish('à garder');
  const gone = await a.api.publish('à supprimer');
  await open(a.page, `/p/${gone.id}`);
  await submit(a.page, tid(tid(a.page, 'post-detail'), 'delete'));
  await expectPath(a.page, '/');
  expect(ids(await readPosts(a.page))).toEqual([keep.id]);
  expect(await visit(a.page, `/p/${gone.id}`)).toBe(404);
  expect((await profileCounts(a.page, a.handle)).posts).toBe(1);
  expect(ids(await readPosts(a.page))).toEqual([keep.id]);
});

test('F3-10 Supprimer depuis une liste retire le message de la page affichée', async ({ account }) => {
  const a = await account();
  for (const path of ['/', `/u/${a.handle}`]) {
    const gone = await a.api.publish('à supprimer');
    await open(a.page, path);
    await submit(a.page, tid(postIn(a.page, gone.id), 'delete'));
    await expect(postIn(a.page, gone.id)).toHaveCount(0);
    expect(await visit(a.page, `/p/${gone.id}`)).toBe(404);
  }
});

test("F3-11 Les réponses d'un message supprimé restent et le disent supprimé", async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const origin = await a.api.publish('origine');
  const reply = await b.api.publish('réponse', origin.id);
  await a.api.remove(origin.id);
  for (const path of [`/p/${reply.id}`, `/u/${b.handle}`, '/']) {
    await open(b.page, path);
    const row = (await readPosts(b.page)).find((p) => p.id === reply.id);
    expect(row, `${path} montre la réponse`).toMatchObject({ text: 'réponse', reply: { deleted: true } });
  }
  expect((await b.api.me()).post_count).toBe(1);
});

test("F3-12 Seul l'auteur voit le bouton de suppression", async ({ account, visitor }) => {
  const [a, b, v] = [await account(), await account(), await visitor()];
  const post = await a.api.publish('à moi');
  for (const [page, buttons] of [[a.page, ['like', 'delete']], [b.page, ['like']], [v.page, []]] as const) {
    await open(page, `/p/${post.id}`);
    expect((await readDetail(page)).post.buttons.filter((x) => page !== v.page || x === 'delete')).toEqual(buttons);
  }
});

test('F3-13 La page d\'un message importé montre ses réponses, des plus anciennes aux plus récentes, par pages de 20', async ({ visitor, data }) => {
  const v = await visitor();
  for (const [id, sizes] of [[1, [20, 20, 5]], [2, [20]]] as const) {
    const pages = await walk(v.page, `/p/${id}`, (p) => readPosts(tid(p, 'replies')));
    expect(pages.map((p) => p.length), `réponses de ${id}`).toEqual(sizes);
    expect(ids(pages.flat())).toEqual(ids(data.repliesOf(id)));
  }
});

test('F3-14 Les messages importés s\'affichent tels que dans le fichier', async ({ visitor, data }) => {
  const v = await visitor();
  const chosen = [...data.posts.slice(10, 65), data.posts[70], data.posts[71], ...data.posts.filter((p) => p.replyTo).slice(0, 5)];
  for (const p of chosen) {
    await open(v.page, `/p/${p.id}`);
    const { post } = await readDetail(v.page);
    expect(post, `message ${p.id}`).toMatchObject({
      id: p.id, handle: p.author.handle, name: p.author.name, text: norm(p.body), date: p.createdAt, likes: p.likes, replies: p.replies,
      reply: p.replyTo === null ? null : { to: String(p.replyTo), deleted: false },
    });
  }
});

test("F3-15 Les liens d'un message mènent à son auteur et à sa page", async ({ account }) => {
  const a = await account();
  const post = await a.api.publish('liens');
  await open(a.page, '/');
  await clickNav(a.page, tid(postIn(a.page, post.id), 'post-author'));
  expect(pathOf(a.page)).toBe(`/u/${a.handle}`);
  await clickNav(a.page, tid(postIn(a.page, post.id), 'post-date'));
  expect(pathOf(a.page)).toBe(`/p/${post.id}`);
});
