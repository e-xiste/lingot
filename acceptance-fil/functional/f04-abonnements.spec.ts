import { test, expect } from '../lib/fixtures';
import { ids, newAccount, norm, open, profileCounts, readAccounts, readPosts, submit, tid, walk } from '../lib/app';
import { readForm, replayForm } from '../lib/forms';
import { sleep } from '../lib/env';

test("F4-01 Suivre puis ne plus suivre met à jour le bouton et les compteurs des deux profils", async ({ account }) => {
  const [a, b] = [await account(), await account()];
  await open(a.page, `/u/${b.handle}`);
  await expect(tid(a.page, 'unfollow')).toHaveCount(0);
  await submit(a.page, tid(a.page, 'follow'));
  await expect(tid(a.page, 'unfollow'), 'la page affichée montre le nouvel état').toHaveCount(1);
  await expect(tid(a.page, 'follow')).toHaveCount(0);
  expect(await profileCounts(a.page, b.handle)).toEqual({ posts: 0, followers: 1, following: 0 });
  await expect(tid(a.page, 'unfollow')).toHaveCount(1);
  expect(await profileCounts(a.page, a.handle)).toEqual({ posts: 0, followers: 0, following: 1 });
  await open(a.page, `/u/${b.handle}`);
  await submit(a.page, tid(a.page, 'unfollow'));
  await expect(tid(a.page, 'follow')).toHaveCount(1);
  expect((await profileCounts(a.page, b.handle)).followers).toBe(0);
  expect((await profileCounts(a.page, a.handle)).following).toBe(0);
});

test('F4-02 Son propre profil ne propose ni de suivre ni de ne plus suivre', async ({ account }) => {
  const a = await account();
  await open(a.page, `/u/${a.handle}`);
  await expect(tid(a.page, 'follow')).toHaveCount(0);
  await expect(tid(a.page, 'unfollow')).toHaveCount(0);
});

test('F4-03 Suivre deux fois, ou ne plus suivre deux fois, réussit et ne change rien', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  // Deux onglets ouverts avant la première action : chacun a son formulaire.
  const twice = async (button: 'follow' | 'unfollow', followers: number) => {
    const forms = [];
    for (let i = 0; i < 2; i++) {
      await open(a.page, `/u/${b.handle}`);
      forms.push(await readForm(tid(a.page, button)));
    }
    for (const f of forms) expect((await replayForm(a.request, f)).status(), `${button} réussit`).toBeLessThan(400);
    expect((await profileCounts(a.page, b.handle)).followers).toBe(followers);
  };
  await twice('follow', 1);
  await twice('unfollow', 0);
});

test('F4-04 Le profil d\'un compte importé montre ses compteurs exacts', async ({ visitor, data }) => {
  const v = await visitor();
  for (const u of data.users) {
    expect(await profileCounts(v.page, u.handle), u.handle).toEqual({
      posts: data.postsOf(u.handle).length, followers: data.followersOf(u.handle).length, following: data.followingOf(u.handle).length,
    });
    expect(norm((await tid(v.page, 'profile-name').textContent()) ?? '')).toBe(u.name);
  }
});

test('F4-05 Le profil montre les messages du plus récent au plus ancien, 20 par page', async ({ visitor, data }) => {
  const v = await visitor();
  for (const [handle, sizes] of [['ana', [20, 20, 5]], ['vingt', [20]], ['muet', [0]]] as const) {
    const pages = await walk(v.page, `/u/${handle}`, readPosts);
    expect(pages.map((p) => p.length), handle).toEqual(sizes);
    expect(ids(pages.flat()), handle).toEqual(ids(data.postsOf(handle)));
  }
});

test('F4-06 Les listes d\'abonnés et d\'abonnements vont du dernier au premier, par pages de 50', async ({ imported, data }) => {
  const me = await imported('muet');
  for (const [handle, sizes] of [['vedette', [50, 7]], ['cinquante', [50]], ['muet', [0]]] as const) {
    const pages = await walk(me.page, `/u/${handle}/followers`, readAccounts);
    expect(pages.map((p) => p.length), `abonnés de ${handle}`).toEqual(sizes);
    expect(pages.flat()).toEqual(data.followersOf(handle));
  }
  for (const [handle, sizes] of [['curieux', [50, 5]], ['suiveur50', [50]], ['muet', [0]]] as const) {
    const pages = await walk(me.page, `/u/${handle}/following`, readAccounts);
    expect(pages.map((p) => p.length), `abonnements de ${handle}`).toEqual(sizes);
    expect(pages.flat()).toEqual(data.followingOf(handle));
  }
});

test('F4-07 Un nouvel abonnement passe en tête des deux listes', async ({ account }) => {
  const [a, b, c] = [await account(), await account(), await account()];
  await a.api.follow(b.handle);
  await sleep(1_100); // les instants sont à la seconde près
  await a.api.follow(c.handle);
  await b.api.follow(c.handle);
  await open(a.page, `/u/${a.handle}/following`);
  expect(await readAccounts(a.page)).toEqual([c.handle, b.handle]);
  await open(a.page, `/u/${c.handle}/followers`);
  expect((await readAccounts(a.page)).sort()).toEqual([a.handle, b.handle].sort());
  await a.api.unfollow(c.handle);
  await open(a.page, `/u/${c.handle}/followers`);
  expect(await readAccounts(a.page)).toEqual([b.handle]);
});

test('F4-08 Un profil est lisible sans compte, avec ses messages', async ({ account, visitor }) => {
  const a = await account(newAccount({ name: 'Profil public' }));
  const post = await a.api.publish('lisible par tous');
  const v = await visitor();
  expect(await profileCounts(v.page, a.handle)).toEqual({ posts: 1, followers: 0, following: 0 });
  expect(ids(await readPosts(v.page))).toEqual([post.id]);
  await expect(tid(v.page, 'current-user')).toHaveCount(0);
});
