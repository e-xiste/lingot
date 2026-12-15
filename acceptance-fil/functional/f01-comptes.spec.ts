import { test, expect, type Visitor } from '../lib/fixtures';
import {
  countOf, expectClosed, expectFormError, expectPath, expectUser, hasSession, login, newAccount, newHandle, open, PASSWORD, postIn,
  publishByForm, signup, submit, tid, tryLogin, trySignup, visit, type Account,
} from '../lib/app';

/** Inscription refusée : form-error, pas de session, et rien d'enregistré (les mêmes valeurs corrigées passent). */
async function refused(v: Visitor, bad: Account, label: string): Promise<void> {
  await test.step(label, async () => {
    await trySignup(v.page, bad);
    await expectFormError(v.page);
    expect(await hasSession(v.page), `${label} : aucune session ouverte`).toBe(false);
  });
}

test("F1-01 L'inscription ouvre la session et mène à l'accueil", async ({ visitor }) => {
  const v = await visitor();
  const c = newAccount();
  await signup(v.page, c);
  await open(v.page, `/u/${c.handle}`);
  await expect(tid(v.page, 'profile-name')).toHaveText(c.name);
  await expect(tid(v.page, 'profile-handle')).toContainText(c.handle);
});

test("F1-02 Une adresse e-mail déjà prise est refusée, quelle que soit sa casse", async ({ visitor }) => {
  const c = newAccount({ email: `Prise.${newHandle()}@Example.test` });
  await signup((await visitor()).page, c);
  for (const email of [c.email, c.email.toLowerCase(), c.email.toUpperCase()]) {
    const other = newAccount({ email });
    const v = await visitor();
    await refused(v, other, email);
    expect(await visit(v.page, `/u/${other.handle}`), 'aucun compte créé').toBe(404);
  }
});

test('F1-03 Un identifiant public déjà pris est refusé', async ({ visitor }) => {
  const c = newAccount();
  await signup((await visitor()).page, c);
  const v = await visitor();
  const other = newAccount({ handle: c.handle });
  await refused(v, other, c.handle);
  await tryLogin(v.page, other);
  await expectFormError(v.page);
  await open(v.page, `/u/${c.handle}`);
  await expect(tid(v.page, 'profile-name'), 'le premier compte est intact').toHaveText(c.name);
});

test('F1-04 Un mot de passe a 8 caractères au moins', async ({ visitor }) => {
  const v = await visitor();
  const c = newAccount({ password: 'abcd123' });
  await refused(v, c, '7 caractères');
  await signup(v.page, { ...c, password: 'abcd1234' });
});

test("F1-05 La longueur de l'identifiant public va de 3 à 15 caractères", async ({ visitor }) => {
  const v = await visitor();
  const long = `${newHandle('abc')}xxxxxx`;
  await refused(v, newAccount({ handle: 'zz' }), '2 caractères');
  await refused(v, newAccount({ handle: long.slice(0, 16) }), '16 caractères');
  await refused(v, newAccount({ handle: '' }), 'vide');
  await signup(v.page, newAccount({ handle: long.slice(0, 15) }));
  // Trois caractères : l'un de ceux que personne n'a encore pris (en « z », hors des termes de F9).
  const probe = await visitor();
  for (;;) {
    const short = `z${newHandle().slice(-2)}`;
    if ((await visit(probe.page, `/u/${short}`)) !== 404) continue;
    await signup(probe.page, newAccount({ handle: short }));
    break;
  }
});

test("F1-06 Une majuscule dans l'identifiant public est refusée", async ({ visitor }) => {
  const v = await visitor();
  const h = newHandle();
  await refused(v, newAccount({ handle: `Z${h.slice(1)}` }), 'majuscule');
  expect(await visit(v.page, `/u/${h}`), 'aucun compte créé en minuscules').toBe(404);
});

test("F1-07 Un identifiant public n'admet que a-z, 0-9 et le souligné", async ({ visitor }) => {
  const v = await visitor();
  for (const c of ['-', '.', 'é', ' ', '@', '/', '<', 'а']) {
    await refused(v, newAccount({ handle: `zab${c}${newHandle().slice(-8)}` }), `caractère « ${c} »`);
  }
  await signup(v.page, newAccount({ handle: `_${newHandle().slice(-10)}_9` }));
});

test('F1-08 Le nom affiché a de 1 à 50 caractères, comptés en points de code', async ({ visitor }) => {
  const v = await visitor();
  await refused(v, newAccount({ name: '' }), 'vide');
  await refused(v, newAccount({ name: ' \t ' }), 'espaces');
  await refused(v, newAccount({ name: 'n'.repeat(51) }), '51 caractères');
  await refused(v, newAccount({ name: '🚲'.repeat(51) }), '51 émojis');
  const c = newAccount({ name: '🚲'.repeat(49) + 'é' });
  await signup(v.page, c);
  await open(v.page, `/u/${c.handle}`);
  await expect(tid(v.page, 'profile-name')).toHaveText(c.name);
});

test('F1-09 Le nom affiché est enregistré sans ses espaces de début et de fin', async ({ account }) => {
  const a = await account({ name: '  Ana  ' });
  expect((await a.api.me()).name).toBe('Ana');
});

test("F1-10 Deux comptes peuvent avoir le même nom affiché", async ({ visitor }) => {
  for (let i = 0; i < 2; i++) await signup((await visitor()).page, newAccount({ name: 'Homonyme' }));
});

test("F1-11 La connexion ne tient pas compte de la casse de l'adresse", async ({ visitor }) => {
  const c = newAccount({ email: `Casse.${newHandle()}@Example.test` });
  await signup((await visitor()).page, c);
  for (const email of [c.email.toLowerCase(), c.email.toUpperCase()]) await login((await visitor()).page, { ...c, email });
});

test("F1-12 Un mauvais mot de passe ou une adresse inconnue n'ouvre pas de session", async ({ visitor }) => {
  const c = newAccount();
  await signup((await visitor()).page, c);
  const v = await visitor();
  for (const bad of [{ ...c, password: `${PASSWORD}x` }, { ...c, password: PASSWORD.toLowerCase() }, newAccount()]) {
    await tryLogin(v.page, bad);
    await expectFormError(v.page);
    expect(await hasSession(v.page)).toBe(false);
  }
});

test('F1-13 La déconnexion ferme la session et mène à la connexion', async ({ account }) => {
  const a = await account();
  await open(a.page, '/');
  await submit(a.page, tid(a.page, 'logout'));
  await expectPath(a.page, '/login');
  for (const path of ['/', '/notifications', '/settings']) await expectClosed(a.page, path);
  await login(a.page, a);
});

test("F1-14 Les comptes importés se connectent avec le mot de passe du fichier", async ({ visitor, data }) => {
  for (const handle of ['ana', 'casse', data.users[59].handle]) {
    const v = await visitor();
    await login(v.page, data.user(handle));
  }
  const v = await visitor();
  await login(v.page, { ...data.user('casse'), email: data.user('casse').email.toLowerCase() });
});

test("F1-15 Toute page d'un compte connecté porte les éléments communs", async ({ account }) => {
  const a = await account();
  const post = await a.api.publish('message');
  for (const path of ['/', `/u/${a.handle}`, `/u/${a.handle}/followers`, `/u/${a.handle}/following`, `/p/${post.id}`, '/notifications', '/search', '/search?q=ana', '/settings']) {
    await test.step(path, async () => {
      await open(a.page, path);
      await expectUser(a.page, a.handle);
      await expect(tid(a.page, 'logout').first()).toBeVisible();
      expect(await countOf(a.page, 'unread-count')).toBe(0);
      const href = await tid(a.page, 'notifications-link').first().evaluate((el) => new URL((el as HTMLAnchorElement).href).pathname);
      expect(href).toBe('/notifications');
    });
  }
});

test('F1-16 Les pages protégées sont fermées à un visiteur anonyme', async ({ visitor }) => {
  const v = await visitor();
  for (const path of ['/', '/u/ana/followers', '/u/ana/following', '/notifications', '/search', '/search?q=ana', '/settings']) await expectClosed(v.page, path);
});

test('F1-17 Les pages publiques se lisent sans compte', async ({ visitor }) => {
  const v = await visitor();
  for (const path of ['/signup', '/login', '/u/ana', '/p/1']) await open(v.page, path);
});

test("F1-18 Ce qui n'existe pas répond 404", async ({ visitor, account }) => {
  const a = await account();
  const v = await visitor();
  const absent = newHandle();
  for (const path of [`/u/${absent}`, '/p/999999999']) {
    expect(await visit(v.page, path), `${path}, anonyme`).toBe(404);
    expect(await visit(a.page, path), `${path}, connecté`).toBe(404);
  }
  for (const path of [`/u/${absent}/followers`, `/u/${absent}/following`, `/${absent}`]) {
    expect(await visit(a.page, path), `${path}, connecté`).toBe(404);
  }
});

test("F1-19 Les nouveaux identifiants ne heurtent pas ceux du fichier", async ({ account, data }) => {
  const a = await account();
  const id = await publishByForm(a.page, 'premier message');
  expect(data.posts.some((p) => p.id === id), `identifiant ${id}`).toBe(false);
  await expect(postIn(a.page, id)).toBeVisible();
  const first = await a.api.post(1);
  expect({ body: first.body, author: first.author.handle }).toEqual({ body: data.posts[0].body, author: data.posts[0].author.handle });
});
