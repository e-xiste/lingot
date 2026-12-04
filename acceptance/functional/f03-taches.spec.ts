import { test, expect } from '../lib/fixtures';
import {
  createList, createTask, deleteTask, editTask, expectFormError, expectPath, label, listPage, open,
  submitNewTask, taskRow, tid, toggleTask,
} from '../lib/app';
import { day } from '../lib/env';

test('F3 création avec échéance', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('liste'));
  const title = label('avec échéance');
  const id = await createTask(page, listId, { title, due: day(10), priority: 'high' });
  expect(await listPage(page, listId)).toEqual([
    expect.objectContaining({ id, title, due: day(10), priority: 'high', done: 'false' }),
  ]);
  // La page de la tâche affiche son titre ; le lien de la ligne y mène.
  const href = await tid(taskRow(page, id), 'task-edit-link').getAttribute('href');
  expect(new URL(href ?? '', page.url()).pathname).toBe(`/tasks/${id}`);
  await open(page, `/tasks/${id}`);
  await expect(tid(page, 'task-title')).toHaveText(title);
});

test('F3 création sans échéance, priorité par défaut normal', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('liste'));
  const title = label('sans échéance');
  const id = await createTask(page, listId, { title });
  expect(await listPage(page, listId)).toEqual([
    expect.objectContaining({ id, title, due: '', priority: 'normal', done: 'false' }),
  ]);
});

test('F3 modification des trois champs', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('liste'));
  const id = await createTask(page, listId, { title: label('avant'), due: day(3) });
  const title = label('après');
  await editTask(page, id, { title, due: day(20), priority: 'low' });
  await expectPath(page, `/lists/${listId}`); // edit-submit mène à la page de la liste
  expect(await listPage(page, listId)).toEqual([
    expect.objectContaining({ id, title, due: day(20), priority: 'low' }),
  ]);
  await open(page, `/tasks/${id}`);
  await expect(tid(page, 'task-title')).toHaveText(title);
  await expect(tid(page, 'edit-title')).toHaveValue(title);
  await expect(tid(page, 'edit-due')).toHaveValue(day(20));
  await expect(tid(page, 'edit-priority')).toHaveValue('low');
});

test('F3 modification : retirer l\'échéance', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('liste'));
  const id = await createTask(page, listId, { title: label('tâche'), due: day(3) });
  await editTask(page, id, { due: '' });
  expect(await listPage(page, listId)).toEqual([expect.objectContaining({ id, due: '' })]);
});

test('F3 terminer puis rouvrir', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('liste'));
  const id = await createTask(page, listId, { title: label('tâche') });
  const other = await createTask(page, listId, { title: label('témoin') });
  await toggleTask(page, listId, id);
  let rows = await listPage(page, listId);
  expect(rows.find((r) => r.id === id)?.done, 'terminée').toBe('true');
  expect(rows.find((r) => r.id === other)?.done, 'la tâche témoin ne bouge pas').toBe('false');
  await toggleTask(page, listId, id);
  rows = await listPage(page, listId);
  expect(rows.find((r) => r.id === id)?.done, 'rouverte').toBe('false');
});

test('F3 suppression', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('liste'));
  const id = await createTask(page, listId, { title: label('à supprimer') });
  const other = await createTask(page, listId, { title: label('témoin') });
  await deleteTask(page, listId, id);
  expect((await listPage(page, listId)).map((r) => r.id)).toEqual([other]);
});

test('F3 titre vide refusé', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('liste'));
  await submitNewTask(page, listId, { title: '' });
  await expectFormError(page);
  expect(await listPage(page, listId)).toEqual([]);
});

test('F3 titre de 201 caractères refusé', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('liste'));
  await submitNewTask(page, listId, { title: 'x'.repeat(201) });
  await expectFormError(page);
  expect(await listPage(page, listId)).toEqual([]);
});

test('F3 titre de 200 caractères accepté', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('liste'));
  const title = label('t').padEnd(200, 'y');
  expect(title).toHaveLength(200);
  await createTask(page, listId, { title });
  expect((await listPage(page, listId)).map((r) => r.title)).toEqual([title]);
});
