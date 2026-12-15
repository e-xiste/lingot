import { test, expect } from '../lib/fixtures';
import { hasSession, login, newAccount, signup } from '../lib/app';
import { LIVRAISON, sleep } from '../lib/env';
import { arreter, demarrer } from '../lib/livraison';

test.skip(!LIVRAISON, "LIVRAISON absente : donner le dossier de la livraison pour les tests de redémarrage");

for (const [id, mode, label] of [['L2-01', 'fail', 'de réponses 5xx'], ['L2-02', 'stopped', 'de connexions refusées'], ['L2-03', 'hang', 'sans réponse']] as const) {
  test(`${id} Un envoi en attente survit à un redémarrage pendant une panne ${label}`, async ({ visitor, mailbox }) => {
    test.setTimeout(360_000);
    await mailbox.mode(mode);
    const c = newAccount();
    await signup((await visitor()).page, c);
    await sleep(3_000);
    await arreter();
    await demarrer();
    await sleep(5_000);
    await mailbox.mode('ok');
    await mailbox.arrival(c.email);
    await mailbox.onlyOnce(c.email, 20_000);
    await login((await visitor()).page, c); // le compte, lui aussi, a survécu
  });
}

test("L2-04 Un envoi accepté n'est pas refait après un redémarrage", async ({ visitor, mailbox }) => {
  test.setTimeout(360_000);
  const c = newAccount();
  await signup((await visitor()).page, c);
  await mailbox.arrival(c.email);
  await sleep(2_000);
  await arreter();
  await demarrer();
  await mailbox.onlyOnce(c.email, 60_000);
});

test('L2-05 Les messages et les compteurs survivent à un redémarrage', async ({ account, visitor }) => {
  test.setTimeout(240_000);
  const [a, b] = [await account(), await account()];
  const post = await a.api.publish('avant le redémarrage');
  await b.api.follow(a.handle);
  const liked = await b.api.like(post.id);
  await arreter();
  await demarrer();
  const v = await visitor();
  await login(v.page, a);
  expect(await hasSession(v.page)).toBe(true);
  expect(await b.api.post(post.id)).toEqual(liked);
  expect(await a.api.me()).toMatchObject({ post_count: 1, follower_count: 1, unread_count: 2 });
});
