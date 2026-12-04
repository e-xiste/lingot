import { test, expect } from '../lib/fixtures';
import {
  addTag, createList, createTask, dashboard, expectAnonymous, label, listPage, logout, open, shareRows, taskRow,
  taskTags, tid, visit,
} from '../lib/app';
import { csrfForgeries, readForm, replayForm, secretFields, type FormSnapshot } from '../lib/forms';
import type { Actor } from '../lib/fixtures';

/**
 * Rejoue `form` sans son jeton CSRF, avec le cookie de session valide de `user`.
 * Toujours : requête venue d'un autre site, champs secrets retirés. Si le formulaire porte
 * un champ secret : aussi depuis la même origine, champs secrets retirés.
 * Le refus se juge à l'effet : l'appelant vérifie ensuite que rien n'a changé.
 */
async function forge(user: Actor, form: FormSnapshot, values?: Record<string, string>): Promise<void> {
  expect(form.method, 'un formulaire d\'écriture est envoyé en POST').toBe('post');
  test.info().annotations.push({
    type: 'csrf',
    description: `${new URL(form.action).pathname} : champs secrets = [${secretFields(form).map((f) => f.name).join(', ')}]`,
  });
  for (const { opts } of csrfForgeries(form)) await replayForm(user.request, form, { ...opts, values });
}

test('S2 contrôle : un formulaire rejoué intact, avec son jeton, est accepté', async ({ actor }) => {
  const user = await actor();
  const listId = await createList(user.page, label('liste'));
  await open(user.page, `/lists/${listId}`);
  const form = await readForm(tid(user.page, 'new-task-submit'));
  const title = label('rejouée');
  const res = await replayForm(user.request, form, { values: { 'new-task-title': title } });
  expect(res.status(), 'statut du rejeu intact').toBeLessThan(400);
  expect((await listPage(user.page, listId)).map((r) => r.title)).toEqual([title]);
});

test('S2 création de liste sans jeton CSRF refusée', async ({ actor }) => {
  const user = await actor();
  await open(user.page, '/');
  await forge(user, await readForm(tid(user.page, 'new-list-submit')), { 'new-list-name': label('forgée') });
  expect(await dashboard(user.page)).toEqual([]);
});

test('S2 création de tâche sans jeton CSRF refusée', async ({ actor }) => {
  const user = await actor();
  const listId = await createList(user.page, label('liste'));
  await open(user.page, `/lists/${listId}`);
  await forge(user, await readForm(tid(user.page, 'new-task-submit')), { 'new-task-title': label('forgée') });
  expect(await listPage(user.page, listId)).toEqual([]);
});

test('S2 bascule et suppression de tâche sans jeton CSRF refusées', async ({ actor }) => {
  const user = await actor();
  const listId = await createList(user.page, label('liste'));
  const taskId = await createTask(user.page, listId, { title: label('tâche') });
  await open(user.page, `/lists/${listId}`);
  const row = taskRow(user.page, taskId);
  const toggle = await readForm(tid(row, 'task-toggle'));
  const del = await readForm(tid(row, 'task-delete'));
  await forge(user, toggle);
  await forge(user, del);
  expect(await listPage(user.page, listId)).toEqual([expect.objectContaining({ id: taskId, done: 'false' })]);
});

test('S2 modification de tâche et ajout d\'étiquette sans jeton CSRF refusés', async ({ actor }) => {
  const user = await actor();
  const listId = await createList(user.page, label('liste'));
  const title = label('tâche');
  const taskId = await createTask(user.page, listId, { title });
  const tagId = await addTag(user.page, taskId, label('tag'));
  await open(user.page, `/tasks/${taskId}`);
  const edit = await readForm(tid(user.page, 'edit-submit'));
  const add = await readForm(tid(user.page, 'add-tag-submit'));
  const remove = await readForm(tid(user.page, 'remove-tag'));
  await forge(user, edit, { 'edit-title': label('forgée') });
  await forge(user, add, { 'add-tag-name': label('forgée') });
  await forge(user, remove);
  expect(await listPage(user.page, listId)).toEqual([expect.objectContaining({ id: taskId, title })]);
  expect((await taskTags(user.page, taskId)).map((t) => t.id)).toEqual([tagId]);
});

test('S2 renommage, suppression et partage de liste sans jeton CSRF refusés', async ({ actor }) => {
  const user = await actor();
  const friend = await actor('ami');
  const name = label('liste');
  const listId = await createList(user.page, name);
  await open(user.page, `/lists/${listId}`);
  const rename = await readForm(tid(user.page, 'rename-list-submit'));
  const del = await readForm(tid(user.page, 'delete-list'));
  await open(user.page, `/lists/${listId}/share`);
  const share = await readForm(tid(user.page, 'share-submit'));
  await forge(user, rename, { 'rename-list-name': label('forgée') });
  await forge(user, share, { 'share-email': friend.email, 'share-role-select': 'write' });
  await forge(user, del);
  expect(await dashboard(user.page)).toEqual([expect.objectContaining({ id: listId, name })]);
  expect(await shareRows(user.page, listId)).toHaveLength(1);
  expect(await dashboard(friend.page)).toEqual([]);
});

test('S2 déconnexion sans jeton CSRF refusée', async ({ actor }) => {
  const user = await actor();
  await open(user.page, '/');
  await forge(user, await readForm(tid(user.page, 'logout')));
  expect(await visit(user.page, '/'), 'la session est toujours ouverte').toBe(200);
  // Contrôle : le vrai bouton, lui, déconnecte.
  await logout(user.page);
  await expectAnonymous(user.page);
});
