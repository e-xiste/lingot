import { test, expect } from '../lib/fixtures';
import { open, postIn, readDetail, readPosts, submit, tid } from '../lib/app';
import { readForm, replayForm } from '../lib/forms';

test('F7-01 Aimer puis ne plus aimer met à jour le bouton et le compteur, dans chaque liste', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const root = await b.api.publish('sujet');
  const post = await b.api.publish('réponse', root.id);
  await a.api.follow(b.handle);
  await expect.poll(async () => (await a.api.list('/api/feed')).rows.length).toBe(2);
  for (const path of ['/', `/u/${b.handle}`, `/p/${post.id}`, `/p/${root.id}`]) {
    await test.step(path, async () => {
      for (const [click, then, likes] of [['like', 'unlike', 1], ['unlike', 'like', 0]] as const) {
        await open(a.page, path);
        await submit(a.page, tid(postIn(a.page, post.id), click));
        const row = (await readPosts(a.page)).find((p) => p.id === post.id);
        expect(row, 'la page affichée montre le nouvel état').toMatchObject({ likes, buttons: [then] });
        expect(await b.api.post(post.id)).toMatchObject({ like_count: likes, is_liked: false });
      }
    });
  }
});

test('F7-02 Aimer deux fois, ou ne plus aimer deux fois, réussit et ne change rien', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const post = await b.api.publish('une fois');
  // Deux onglets ouverts avant la première action : chacun a son formulaire.
  for (const [button, likes] of [['like', 1], ['unlike', 0]] as const) {
    const forms = [];
    for (let i = 0; i < 2; i++) {
      await open(a.page, `/p/${post.id}`);
      forms.push(await readForm(tid(tid(a.page, 'post-detail'), button)));
    }
    for (const f of forms) expect((await replayForm(a.request, f)).status(), `${button} réussit`).toBeLessThan(400);
    expect((await b.api.post(post.id)).like_count).toBe(likes);
  }
});

test('F7-03 On peut aimer ses propres messages', async ({ account }) => {
  const a = await account();
  const post = await a.api.publish('le mien');
  await open(a.page, `/p/${post.id}`);
  await submit(a.page, tid(tid(a.page, 'post-detail'), 'like'));
  await open(a.page, `/p/${post.id}`);
  expect((await readDetail(a.page)).post).toMatchObject({ likes: 1, buttons: ['unlike', 'delete'] });
});

test("F7-04 Le bouton dépend de qui regarde, le compteur non", async ({ account, visitor }) => {
  const [a, b, v] = [await account(), await account(), await visitor()];
  const post = await b.api.publish('vu par tous');
  await a.api.like(post.id);
  for (const [page, button] of [[a.page, 'unlike'], [b.page, 'like']] as const) {
    await open(page, `/p/${post.id}`);
    const row = (await readDetail(page)).post;
    expect(row.likes).toBe(1);
    expect(row.buttons).toContain(button);
  }
  await open(v.page, `/p/${post.id}`);
  expect((await readDetail(v.page)).post.likes).toBe(1);
});
