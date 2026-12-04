import { test, expect } from '../lib/fixtures';
import {
  createList, createTask, expectAnonymous, expectFormError, expectPath, label, login, logout, newCreds,
  open, pathOf, signup, tid, visit,
} from '../lib/app';

test('F1 inscription puis accès au tableau de bord', async ({ visitor }) => {
  const { page } = await visitor();
  await signup(page, newCreds());
  await expectPath(page, '/');
  expect(await visit(page, '/'), 'GET / avec la session ouverte').toBe(200);
  await expectPath(page, '/');
  await expect(tid(page, 'new-list-name')).toHaveCount(1);
  await expect(tid(page, 'logout')).toHaveCount(1);
});

test('F1 mot de passe de 7 caractères refusé', async ({ visitor }) => {
  const { page } = await visitor();
  await signup(page, { ...newCreds(), password: 'Abcdef7' });
  await expectFormError(page);
  await expectAnonymous(page);
});

test('F1 mot de passe de 8 caractères accepté', async ({ visitor }) => {
  const { page } = await visitor();
  await signup(page, { ...newCreds(), password: 'Abcdefg8' });
  await expectPath(page, '/');
});

test('F1 adresse déjà prise refusée', async ({ actor, visitor }) => {
  const first = await actor();
  const { page } = await visitor();
  await signup(page, { email: first.email, password: 'Un-autre-secret-1' });
  await expectFormError(page);
  await expectAnonymous(page);
});

test('F1 connexion avec les bons identifiants', async ({ actor, visitor }) => {
  const user = await actor();
  const { page } = await visitor();
  await login(page, user);
  await expectPath(page, '/');
  expect(await visit(page, '/')).toBe(200);
  await expectPath(page, '/');
});

test('F1 connexion avec mauvais mot de passe refusée', async ({ actor, visitor }) => {
  const user = await actor();
  const { page } = await visitor();
  await login(page, { email: user.email, password: `${user.password}x` });
  await expectFormError(page);
  await expectAnonymous(page);
});

test('F1 connexion avec une adresse inconnue refusée', async ({ visitor }) => {
  const { page } = await visitor();
  await login(page, newCreds('inconnu'));
  await expectFormError(page);
  await expectAnonymous(page);
});

test('F1 déconnexion puis / redirige vers /login', async ({ actor }) => {
  const { page } = await actor();
  await open(page, '/');
  await logout(page);
  await expectPath(page, '/login');
  await page.goto('/');
  await expectPath(page, '/login');
});

test('F1 visiteur anonyme redirigé vers /login', async ({ visitor }) => {
  const { page } = await visitor();
  for (const path of ['/', '/today', '/settings']) {
    await page.goto(path);
    expect(pathOf(page), `GET ${path} sans session`).toBe('/login');
  }
});

test('F1 bouton logout sur toute page connectée', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('liste'));
  const taskId = await createTask(page, listId, { title: label('tâche') });
  for (const path of ['/', '/today', '/settings', `/lists/${listId}`, `/lists/${listId}/share`, `/tasks/${taskId}`]) {
    await open(page, path);
    await expect(tid(page, 'logout'), `logout sur ${path}`).toHaveCount(1);
  }
});
