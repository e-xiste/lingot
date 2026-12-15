import { test, expect } from '../lib/fixtures';
import { newAccount, newHandle, open, setField, tid, visit } from '../lib/app';
import { readForm, replayForm } from '../lib/forms';

test('C2-01 N comptes suivent en même temps : le compteur augmente de N', async ({ account, crowd }) => {
  const a = await account();
  await Promise.all(crowd.map((m) => m.api.follow(a.handle)));
  expect(await a.api.me()).toMatchObject({ follower_count: crowd.length, unread_count: crowd.length });
  expect((await a.api.all(`/api/users/${a.handle}/followers`, 100)).flat()).toHaveLength(crowd.length);
  await Promise.all(crowd.slice(0, 10).map((m) => m.api.unfollow(a.handle)));
  expect(await a.api.me()).toMatchObject({ follower_count: crowd.length - 10, unread_count: crowd.length - 10 });
});

test('C2-02 Le même compte suit N fois en même temps : le compteur augmente de 1', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  for (let round = 0; round < 3; round++) {
    await Promise.all(Array.from({ length: 20 }, () => b.api.follow(a.handle)));
    expect(await a.api.me()).toMatchObject({ follower_count: 1, unread_count: 1 });
    expect((await b.api.me()).following_count).toBe(1);
    await Promise.all(Array.from({ length: 20 }, () => b.api.unfollow(a.handle)));
    expect(await a.api.me()).toMatchObject({ follower_count: 0, unread_count: 0 });
    expect((await b.api.me()).following_count).toBe(0);
  }
});

test('C2-03 Un compte en suit N en même temps : son compteur augmente de N', async ({ account, crowd }) => {
  const a = await account();
  await Promise.all(crowd.map((m) => a.api.follow(m.handle)));
  expect((await a.api.me()).following_count).toBe(crowd.length);
});

test('C2-04 N inscriptions simultanées avec la même adresse ou le même identifiant en créent une seule', async ({ visitor }) => {
  for (const same of ['email', 'handle'] as const) {
    const shared = newAccount();
    const tries = await Promise.all(Array.from({ length: 6 }, async () => {
      const v = await visitor();
      const c = newAccount({ [same]: shared[same], name: newHandle() });
      await open(v.page, '/signup');
      for (const [id, value] of [['signup-email', c.email], ['signup-password', c.password], ['signup-handle', c.handle], ['signup-name', c.name]]) {
        await setField(tid(v.page, id), value);
      }
      return { v, c, form: await readForm(tid(v.page, 'signup-submit')) };
    }));
    const res = await Promise.all(tries.map((t) => replayForm(t.v.request, t.form)));
    for (const r of res) expect(r.status(), `même ${same}`).toBeLessThan(500);
    // Chaque tentative a son propre nom : le compte créé désigne la seule qui a réussi.
    let opened = 0;
    for (const t of tries) {
      await visit(t.v.page, '/');
      if ((await tid(t.v.page, 'current-user').count()) > 0) opened++;
    }
    expect(opened, `même ${same} : une seule session ouverte`).toBe(1);
    if (same === 'email') {
      const statuses = await Promise.all(tries.map((t) => visit(t.v.page, `/u/${t.c.handle}`)));
      expect(statuses.filter((s) => s === 200)).toHaveLength(1);
    }
  }
});
