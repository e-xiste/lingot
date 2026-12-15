import { test, expect, type Actor } from '../lib/fixtures';
import { ids, newAccount, norm, open, postIn, readPosts, setField, submit, tid, type PostRow } from '../lib/app';
import { sleep } from '../lib/env';
import type { Page } from '@playwright/test';

/** Ouvre le fil avec JavaScript et marque la page : la marque disparaît si elle se recharge. */
async function openLive(page: Page): Promise<void> {
  await open(page, '/');
  await page.evaluate(() => ((window as unknown as { __mark: number }).__mark = 1));
  await sleep(1_500); // le temps que la page ouvre sa liaison
}
const marked = (page: Page) => page.evaluate(() => (window as unknown as { __mark?: number }).__mark === 1);

async function arrives(page: Page, id: number): Promise<PostRow> {
  await expect(postIn(page, id), `le message ${id} apparaît en moins de 5 s`).toBeVisible({ timeout: 5_000 });
  expect(await marked(page), "la page n'a pas été rechargée").toBe(true);
  const rows = await readPosts(page);
  expect(rows[0].id, 'en tête de liste').toBe(id);
  return rows[0];
}

const live = { javaScript: true };

test("F6-01 Le message d'un compte suivi apparaît en tête du fil ouvert, avec tous ses éléments", async ({ account }) => {
  const [a, b] = [await account({ name: 'Auteur & Cie' }), await account({}, live)];
  await b.api.follow(a.handle);
  await openLive(b.page);
  const post = await a.api.publish('en direct\nsur deux lignes');
  const row = await arrives(b.page, post.id);
  expect(row).toEqual({
    id: post.id, handle: a.handle, href: `/u/${a.handle}`, name: 'Auteur & Cie', text: 'en direct\nsur deux lignes', date: post.created_at,
    dateHref: `/p/${post.id}`, likes: 0, replies: 0, reply: null, buttons: ['like'],
  });
});

test('F6-02 Son propre message, publié depuis un autre navigateur, apparaît aussi', async ({ account }) => {
  const a = await account({}, live);
  await openLive(a.page);
  const post = await a.api.publish("d'ailleurs");
  expect((await arrives(a.page, post.id)).buttons).toEqual(['like', 'delete']);
});

test('F6-03 Le texte en cours de saisie est conservé', async ({ account }) => {
  const [a, b] = [await account(), await account({}, live)];
  await b.api.follow(a.handle);
  await openLive(b.page);
  await tid(b.page, 'post-body').click();
  await b.page.keyboard.type('je suis en train');
  const post = await a.api.publish('interruption');
  await arrives(b.page, post.id);
  await expect(tid(b.page, 'post-body')).toHaveValue('je suis en train');
});

test('F6-04 Plusieurs messages arrivent une fois chacun, dans l\'ordre du fil', async ({ account }) => {
  const [a, b] = [await account(), await account({}, live)];
  const old = await a.api.publish('ancien');
  await b.api.follow(a.handle);
  await expect.poll(async () => (await b.api.list('/api/feed')).rows.length).toBe(1);
  await openLive(b.page);
  const sent = [old.id];
  for (let i = 1; i <= 4; i++) sent.unshift((await a.api.publish(`suite ${i}`)).id);
  await expect.poll(async () => ids(await readPosts(b.page)), { timeout: 5_000 }).toEqual(sent);
  await sleep(2_000);
  expect(ids(await readPosts(b.page)), 'aucun doublon').toEqual(sent);
});

test('F6-05 Une réponse arrive avec le lien à son message d\'origine', async ({ account }) => {
  const [a, b] = [await account(), await account({}, live)];
  const origin = await b.api.publish('question');
  await b.api.follow(a.handle);
  await openLive(b.page);
  const reply = await a.api.publish('réponse', origin.id);
  expect((await arrives(b.page, reply.id)).reply).toEqual({ to: String(origin.id), deleted: false });
});

test('F6-06 Les boutons d\'un message arrivé en direct fonctionnent', async ({ account }) => {
  const [a, b] = [await account(), await account({}, live)];
  await b.api.follow(a.handle);
  await openLive(b.page);
  const post = await a.api.publish('aimez-moi');
  await arrives(b.page, post.id);
  await tid(postIn(b.page, post.id), 'like').click();
  await expect.poll(async () => (await a.api.post(post.id)).like_count).toBe(1);
  await expect(tid(postIn(b.page, post.id), 'unlike')).toBeVisible();
});

test("F6-07 Le message d'un compte qu'on ne suit pas n'apparaît pas", async ({ account }) => {
  const [a, b, c] = [await account(), await account(), await account({}, live)];
  await c.api.follow(a.handle);
  await openLive(c.page);
  const stranger = await b.api.publish("d'un inconnu");
  const post = await a.api.publish('suivi');
  await arrives(c.page, post.id);
  await sleep(3_000);
  await expect(postIn(c.page, stranger.id)).toHaveCount(0);
});

test('F6-08 Publier avec JavaScript montre le message une seule fois', async ({ account }) => {
  const a: Actor = await account({}, live);
  await openLive(a.page);
  await setField(tid(a.page, 'post-body'), 'une seule fois');
  await tid(a.page, 'post-submit').click();
  await expect.poll(async () => (await readPosts(a.page)).map((p) => p.text), { timeout: 5_000 }).toEqual(['une seule fois']);
  await sleep(3_000);
  expect((await readPosts(a.page)).map((p) => p.text)).toEqual(['une seule fois']);
  expect((await a.api.me()).post_count).toBe(1);
});

test('F6-09 Toutes les pages et actions fonctionnent JavaScript coupé', async ({ account }) => {
  const off = { javaScript: false };
  const [a, b] = [await account(newAccount({ name: 'Sans script' }), off), await account({}, off)];
  const post = await b.api.publish('cible');
  await open(a.page, `/u/${b.handle}`);
  await submit(a.page, tid(a.page, 'follow'));
  await expect(tid(a.page, 'unfollow')).toHaveCount(1);
  await submit(a.page, tid(postIn(a.page, post.id), 'like'));
  await expect(tid(postIn(a.page, post.id), 'unlike')).toHaveCount(1);
  await open(a.page, `/p/${post.id}`);
  await setField(tid(a.page, 'reply-body'), 'réponse');
  await submit(a.page, tid(a.page, 'reply-submit'));
  await open(a.page, '/');
  const rows = await readPosts(a.page);
  expect(rows.map((r) => norm(r.text))).toContain('réponse');
  await submit(a.page, tid(postIn(a.page, rows.find((r) => r.text === 'réponse')!.id), 'delete'));
  await open(b.page, '/notifications');
  await submit(b.page, tid(b.page, 'mark-all-read'));
  await expect(tid(b.page, 'unread-count').first()).toHaveAttribute('data-count', '0');
  expect(await b.api.user(b.handle)).toMatchObject({ follower_count: 1 });
  expect(await b.api.post(post.id)).toMatchObject({ like_count: 1, reply_count: 0 });
  await submit(a.page, tid(a.page, 'logout'));
});
