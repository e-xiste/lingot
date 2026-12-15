import type { Page } from '@playwright/test';
import { test, expect } from '../lib/fixtures';
import {
  fillSignup, ids, newAccount, norm, open, postIn, readPosts, setField, submitPlain, tid, visit,
} from '../lib/app';
import { sleep } from '../lib/env';

/** Chaque charge, si elle s'exécute, pose window.__xss. Le texte doit s'afficher tel quel. */
const PAYLOADS = [
  '<script>window.__xss=1</script>',
  '<img src=x onerror="window.__xss=1">',
  '"><svg onload="window.__xss=1">',
  "' onmouseover='window.__xss=1' autofocus onfocus='window.__xss=1' x='",
  '</textarea></title></script><script>window.__xss=1</script>',
  '&lt;b&gt; &amp;amp; <b>gras</b> {{7*7}} ${7*7}',
];
const js = { javaScript: true };

async function expectSafe(page: Page, where: string): Promise<void> {
  await sleep(150);
  expect(await page.evaluate(() => (window as unknown as { __xss?: number }).__xss ?? null), `${where} : aucun script exécuté`).toBeNull();
}

test('S1-01 Le balisage d\'un message s\'affiche tel quel dans chaque page', async ({ account }) => {
  const [a, b] = [await account(), await account({}, js)];
  await b.api.follow(a.handle);
  for (const text of PAYLOADS) {
    const root = await a.api.publish(text);
    const reply = await a.api.publish(text, root.id);
    await expect.poll(async () => ids((await b.api.list<{ id: number }>('/api/feed')).rows), { timeout: 5_000 }).toContain(reply.id);
    for (const path of ['/', `/u/${a.handle}`, `/p/${root.id}`]) {
      await open(b.page, path);
      const rows = await readPosts(b.page);
      expect(rows.find((r) => r.id === (path.startsWith('/p') ? root.id : reply.id))?.text, `${path} : ${text}`).toBe(norm(text));
      await expectSafe(b.page, path);
    }
    expect((await readPosts(b.page)).find((r) => r.id === reply.id)?.text, `réponse : ${text}`).toBe(norm(text));
  }
});

test('S1-02 Le balisage d\'un nom affiché reste du texte partout où il paraît', async ({ account }) => {
  for (const name of PAYLOADS.map((p) => p.slice(0, 50))) {
    const [a, b] = [await account({ name }), await account({}, js)];
    const post = await b.api.publish('cible');
    await a.api.follow(b.handle);
    await b.api.follow(a.handle);
    await a.api.like(post.id);
    const own = await a.api.publish('un message', post.id);
    for (const path of ['/', `/u/${a.handle}`, `/u/${b.handle}/followers`, `/u/${b.handle}/following`, `/p/${post.id}`, '/notifications', `/search?q=${a.handle}`]) {
      await open(b.page, path);
      await expectSafe(b.page, `${path}, nom ${name}`);
    }
    await open(b.page, `/p/${own.id}`);
    expect(norm((await tid(postIn(b.page, own.id), 'post-author-name').textContent()) ?? '')).toBe(norm(name));
    await open(b.page, `/u/${a.handle}`);
    expect(norm((await tid(b.page, 'profile-name').textContent()) ?? '')).toBe(norm(name));
    await open(a.page, '/');
    expect((await readPosts(a.page))[0].name).toBe(norm(name));
  }
});

test('S1-03 Le balisage reste du texte dans un message arrivé en direct', async ({ account }) => {
  const [a, b] = [await account({ name: PAYLOADS[1] }), await account({}, js)];
  await b.api.follow(a.handle);
  await open(b.page, '/');
  await sleep(1_500);
  for (const text of PAYLOADS) {
    const post = await a.api.publish(text);
    await expect(postIn(b.page, post.id)).toBeVisible({ timeout: 5_000 });
    expect((await readPosts(b.page)).find((r) => r.id === post.id)).toMatchObject({ text: norm(text), name: PAYLOADS[1] });
  }
  await expectSafe(b.page, 'fil en direct');
});

test('S1-04 Une saisie refusée est réaffichée sans danger', async ({ account, visitor }) => {
  const [a, v] = [await account({}, js), await visitor(js)];
  for (const p of PAYLOADS) {
    await open(a.page, '/');
    await setField(tid(a.page, 'post-body'), p + 'x'.repeat(281));
    await submitPlain(a.page, tid(a.page, 'post-submit'));
    await expectSafe(a.page, `publication ${p}`);
    await visit(a.page, `/search?q=${encodeURIComponent(p)}`);
    await expectSafe(a.page, `recherche ${p}`);
    await open(v.page, '/signup');
    await fillSignup(v.page, newAccount({ handle: p, name: p + 'x'.repeat(60), email: `${p}@example.test` }));
    await submitPlain(v.page, tid(v.page, 'signup-submit'));
    await expectSafe(v.page, `inscription ${p}`);
    await open(v.page, '/login');
    await setField(tid(v.page, 'login-email'), p);
    await setField(tid(v.page, 'login-password'), p);
    await submitPlain(v.page, tid(v.page, 'login-submit'));
    await expectSafe(v.page, `connexion ${p}`);
  }
});

test("S1-05 Le balisage d'une URL n'est pas rendu", async ({ account }) => {
  const a = await account({}, js);
  for (const p of PAYLOADS) {
    for (const path of [`/u/${encodeURIComponent(p)}`, `/p/${encodeURIComponent(p)}`, `/${encodeURIComponent(p)}`, `/?cursor=${encodeURIComponent(p)}`]) {
      await visit(a.page, path);
      await expectSafe(a.page, path);
    }
  }
});
