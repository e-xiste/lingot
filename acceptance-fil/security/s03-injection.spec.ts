import { test, expect } from '../lib/fixtures';
import { expectFormError, hasSession, newAccount, open, readAccounts, readPosts, tid, tryLogin, trySignup, visit } from '../lib/app';

const SQL = ["' OR '1'='1", "' OR 1=1 -- ", "'; DROP TABLE posts; --", '" OR ""="', "\\' OR 1=1#", "1) OR (1=1"];

test('S3-01 La recherche ne se laisse pas injecter', async ({ account }) => {
  const a = await account();
  for (const q of [...SQL, "ana' --", "an'||'a", 'an*', 'an?', '[a-z]na', '.*', '^ana', '\\', "''", 'a\u0000a']) {
    const status = await visit(a.page, `/search?q=${encodeURIComponent(q)}`);
    expect(status, `page, ${JSON.stringify(q)}`).toBeLessThan(500);
    expect(await readAccounts(a.page), `page, ${JSON.stringify(q)}`).toEqual([]);
    const r = await a.api.call('GET', `/api/search?q=${encodeURIComponent(q)}`);
    expect([200, 400], `API, ${JSON.stringify(q)}`).toContain(r.status);
    expect(r.json?.rows ?? []).toEqual([]);
  }
});

test('S3-02 La connexion ne se laisse pas injecter', async ({ visitor }) => {
  const v = await visitor();
  for (const s of SQL) {
    for (const c of [{ email: `ana@example.test${s}`, password: s }, { email: s, password: s }, { email: 'ana@example.test', password: s }]) {
      await tryLogin(v.page, c);
      await expectFormError(v.page);
      expect(await hasSession(v.page), JSON.stringify(c)).toBe(false);
    }
  }
});

test('S3-03 Un texte en forme de requête est enregistré tel quel', async ({ account }) => {
  const a = await account();
  for (const s of SQL) {
    const post = await a.api.publish(`x ${s.trim()}`);
    expect(post.body).toBe(`x ${s.trim()}`);
  }
  await open(a.page, '/');
  expect(await readPosts(a.page)).toHaveLength(SQL.length);
  expect((await a.api.user('ana')).post_count).toBe(45);
});

test('S3-04 Un identifiant mal formé dans une URL est refusé sans erreur du serveur', async ({ account }) => {
  const a = await account();
  const segments = ['1 OR 1=1', "1'", 'abc', '-1', '1.5', '0x1', '99999999999999999999999', '%00', '../1'].map(encodeURIComponent);
  for (const s of segments) {
    expect([400, 404], `/p/${s}`).toContain(await visit(a.page, `/p/${s}`));
    for (const [method, path] of [['GET', `/api/posts/${s}`], ['DELETE', `/api/posts/${s}`], ['PUT', `/api/posts/${s}/like`], ['GET', `/api/posts/${s}/replies`]]) {
      expect([400, 404], `${method} ${path}`).toContain((await a.api.call(method, path)).status);
    }
  }
  for (const s of ["ana'--", "' OR '1'='1", 'ana%', '%', '_na'].map(encodeURIComponent)) {
    expect([400, 404], `/u/${s}`).toContain(await visit(a.page, `/u/${s}`));
    for (const path of [`/api/users/${s}`, `/api/users/${s}/posts`]) expect([400, 404], path).toContain((await a.api.call('GET', path)).status);
  }
});

test("S3-05 Un corps ou un paramètre inattendu ne provoque pas d'erreur du serveur", async ({ account, visitor }) => {
  const a = await account();
  for (const raw of ['{', 'null', '[]', '"texte"', '42', '{"body":"x","reply_to":1.5}', '{"body":"x","reply_to":-1}', '{"body":"x","reply_to":99999999999999999999999}']) {
    const r = await a.api.call('POST', '/api/posts', raw);
    expect(r.status, raw).toBe(400);
  }
  for (const q of ['q[]=ana', 'q=%ff%fe', 'cursor[]=1', 'limit[]=1']) {
    for (const path of ['/search', '/', '/api/feed', '/api/search']) {
      const status = path.startsWith('/api') ? (await a.api.call('GET', `${path}?${q}`)).status : await visit(a.page, `${path}?${q}`);
      expect(status, `${path}?${q}`).toBeLessThan(500);
    }
  }
  expect((await a.api.me()).post_count).toBe(0);
  const v = await visitor();
  const c = newAccount({ name: SQL[2], email: `${newAccount().handle}'--@example.test` });
  await trySignup(v.page, c);
  await expect(tid(v.page, 'form-error').or(tid(v.page, 'current-user')).first(), 'compte créé ou refus').toBeAttached();
});
