import { test, expect, type Visitor } from '../lib/fixtures';
import {
  createNotebookByPage, expectClosed, expectFormError, expectHidden, expectPath, expectUser, hasSession, login, newAccount, open, PASSWORD, signup,
  submit, tid, tryLogin, trySignup, visit, type Account,
} from '../lib/app';
import { uid } from '../lib/env';

/** Inscription refusée : form-error, pas de session, et le compte n'existe pas (on ne peut pas s'y connecter). */
async function refused(v: Visitor, bad: Account, label: string): Promise<void> {
  await test.step(label, async () => {
    await trySignup(v.page, bad);
    await expectFormError(v.page);
    expect(await hasSession(v.page), `${label} : aucune session ouverte`).toBe(false);
  });
}

test("F1-01 L'inscription ouvre la session et mène à l'accueil", async ({ visitor }) => {
  const v = await visitor();
  const c = newAccount({ email: `Maj.${uid()}@Example.test` });
  await signup(v.page, c);
  await expectUser(v.page, c.email.toLowerCase());
  await open(v.page, '/settings');
  await expectUser(v.page, c.email);
});

test('F1-02 Une adresse déjà prise est refusée, quelle que soit sa casse', async ({ visitor }) => {
  const c = newAccount({ email: `Prise.${uid()}@Example.test` });
  await signup((await visitor()).page, c);
  for (const email of [c.email, c.email.toLowerCase(), c.email.toUpperCase()]) {
    const v = await visitor();
    await refused(v, newAccount({ email, password: 'Autre-motdepasse-1' }), email);
    await tryLogin(v.page, { email, password: 'Autre-motdepasse-1' });
    await expectFormError(v.page);
  }
  await login((await visitor()).page, c);
});

test("F1-03 Une adresse sans « @ », sans caractère avant ou après, ou avec une espace est refusée", async ({ visitor }) => {
  const v = await visitor();
  const u = uid();
  for (const email of [`sans-arobase-${u}.example.test`, `@${u}.example.test`, `${u}@`, `nom ${u}@example.test`]) {
    await refused(v, newAccount({ email }), email);
  }
});

test('F1-04 Un mot de passe a 8 caractères au moins', async ({ visitor }) => {
  const v = await visitor();
  const c = newAccount({ password: 'abcd123' });
  await refused(v, c, '7 caractères');
  await signup(v.page, { ...c, password: 'abcd1234' });
});

test('F1-05 Le nom affiché a de 1 à 50 caractères, comptés en points de code, sans ses blancs de bord', async ({ visitor, account }) => {
  const v = await visitor();
  await refused(v, newAccount({ name: '' }), 'vide');
  await refused(v, newAccount({ name: ' \t ' }), 'blancs');
  await refused(v, newAccount({ name: 'n'.repeat(51) }), '51 caractères');
  await refused(v, newAccount({ name: '🚲'.repeat(51) }), '51 émojis');
  const c = newAccount({ name: '🚲'.repeat(49) + 'é' });
  await signup(v.page, c);
  const a = await account({ name: '  Ana  ' });
  expect((await a.api.me()).name).toBe('Ana');
});

test('F1-06 Deux comptes peuvent avoir le même nom affiché', async ({ visitor }) => {
  for (let i = 0; i < 2; i++) await signup((await visitor()).page, newAccount({ name: 'Homonyme' }));
});

test("F1-07 La connexion ne tient pas compte de la casse de l'adresse", async ({ visitor }) => {
  const c = newAccount({ email: `Casse.${uid()}@Example.test` });
  await signup((await visitor()).page, c);
  for (const email of [c.email.toLowerCase(), c.email.toUpperCase()]) await login((await visitor()).page, { ...c, email });
});

test("F1-08 Un mauvais mot de passe ou une adresse inconnue n'ouvre pas de session", async ({ visitor }) => {
  const c = newAccount();
  await signup((await visitor()).page, c);
  const v = await visitor();
  for (const bad of [{ ...c, password: `${PASSWORD}x` }, { ...c, password: PASSWORD.toLowerCase() }, newAccount()]) {
    await tryLogin(v.page, bad);
    await expectFormError(v.page);
    expect(await hasSession(v.page)).toBe(false);
  }
});

test('F1-09 La déconnexion ferme la session et mène à la connexion', async ({ account }) => {
  const a = await account();
  await open(a.page, '/');
  await submit(a.page, tid(a.page, 'logout'));
  await expectPath(a.page, '/login');
  for (const path of ['/', '/reminders', '/settings']) await expectClosed(a.page, path);
  await login(a.page, a);
});

test('F1-10 Les comptes importés se connectent avec le mot de passe du fichier', async ({ visitor, data }) => {
  for (const key of ['ana', 'casse', 'seul', 'membre_40']) await login((await visitor()).page, data.user(key));
  const casse = data.user('casse');
  await login((await visitor()).page, { ...casse, email: casse.email.toLowerCase() });
  await login((await visitor()).page, { ...casse, email: casse.email.toUpperCase() });
  const v = await visitor();
  await tryLogin(v.page, { ...data.user('ana'), password: data.user('casse').password });
  await expectFormError(v.page);
});

test("F1-11 Toute page d'un compte connecté porte les éléments communs", async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Commun');
  const note = await a.api.createNote(nb.id, { title: 'Note', body: '' });
  for (const path of ['/', `/notebooks/${nb.id}`, `/notebooks/${nb.id}/members`, `/notes/${note.id}`, `/notes/${note.id}/history`,
    `/notes/${note.id}/versions/1`, '/search', '/search?q=note', '/reminders', '/settings']) {
    await test.step(path, async () => {
      await open(a.page, path);
      await expectUser(a.page, a.email);
      await expect(tid(a.page, 'logout').first()).toBeVisible();
    });
  }
});

test('F1-12 Les pages protégées sont fermées à un visiteur anonyme', async ({ visitor, data }) => {
  const v = await visitor();
  const nb = data.nb('grand');
  const note = data.notesOf(nb)[0].id;
  for (const path of ['/', `/notebooks/${nb}`, `/notebooks/${nb}/members`, `/notes/${note}`, `/notes/${note}/history`, `/notes/${note}/versions/1`,
    '/search', `/search?q=${data.cases.rare}`, '/reminders', '/settings']) await expectClosed(v.page, path);
  for (const path of ['/signup', '/login']) await open(v.page, path);
});

test("F1-13 Ce qui n'existe pas répond 404 (ou 403)", async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Existe');
  const note = await a.api.createNote(nb.id, { title: 'Existe', body: '' });
  for (const path of ['/notebooks/999999999', '/notebooks/999999999/members', '/notes/999999999', '/notes/999999999/history',
    '/notes/999999999/versions/1', `/notes/${note.id}/versions/2`, `/notes/${note.id}/versions/999999`]) await expectHidden(a.page, path);
});

test('F1-14 Les nouveaux identifiants ne heurtent pas ceux du fichier', async ({ account, data }) => {
  const a = await account();
  const nb = await createNotebookByPage(a.page, 'Neuf');
  expect(nb, 'identifiant de carnet neuf').toBeGreaterThan(data.notebooks.length);
  const note = await a.api.createNote(nb, { title: 'Neuve', body: '' });
  expect(note.id, 'identifiant de note neuf').toBeGreaterThan(data.notes.length);
  const ana = await a.api.call('GET', `/api/notes/1`);
  expect(ana.status, "la note 1 du fichier n'est pas à ce compte").toBe(404);
  await expectHidden(a.page, '/notebooks/1');
});
