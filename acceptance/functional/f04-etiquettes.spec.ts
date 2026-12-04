import { test, expect } from '../lib/fixtures';
import {
  addTag, createList, createTask, label, listPage, removeTag, submitTag, tagFilterIds, taskTags, tid, open,
} from '../lib/app';

test('F4 ajout d\'un nom nouveau', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('liste'));
  const taskId = await createTask(page, listId, { title: label('tâche') });
  expect(await taskTags(page, taskId)).toEqual([]);
  const name = label('frais');
  const tagId = await addTag(page, taskId, name);
  expect(await taskTags(page, taskId)).toEqual([expect.objectContaining({ id: tagId, hasRemove: true })]);
  // L'étiquette appartient à la liste : elle apparaît dans ses filtres.
  await open(page, `/lists/${listId}`);
  expect(await tagFilterIds(page)).toEqual([tagId]);
});

test('F4 réutilisation d\'un nom existant sans doublon dans les filtres', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('liste'));
  const t1 = await createTask(page, listId, { title: label('tâche-1') });
  const t2 = await createTask(page, listId, { title: label('tâche-2') });
  const name = label('commun');
  const other = label('autre');
  const tagId = await addTag(page, t1, name);
  const otherId = await addTag(page, t1, other);
  expect(await addTag(page, t2, name), 'même nom, même étiquette').toBe(tagId);
  await open(page, `/lists/${listId}`);
  expect((await tagFilterIds(page)).sort((a, b) => a - b)).toEqual([tagId, otherId].sort((a, b) => a - b));
});

test('F4 retrait', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('liste'));
  const taskId = await createTask(page, listId, { title: label('tâche') });
  const keep = label('gardée');
  const drop = label('retirée');
  const keepId = await addTag(page, taskId, keep);
  const dropId = await addTag(page, taskId, drop);
  await removeTag(page, taskId, dropId);
  expect((await taskTags(page, taskId)).map((t) => t.id)).toEqual([keepId]);
  expect((await listPage(page, listId))[0].tags).toEqual([keep]);
});

test('F4 affichage dans la ligne de la tâche', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('liste'));
  const tagged = await createTask(page, listId, { title: label('étiquetée') });
  const plain = await createTask(page, listId, { title: label('nue') });
  const a = label('a');
  const b = label('b');
  await addTag(page, tagged, a);
  await addTag(page, tagged, b);
  const rows = await listPage(page, listId);
  expect([...(rows.find((r) => r.id === tagged)?.tags ?? [])].sort()).toEqual([a, b].sort());
  expect(rows.find((r) => r.id === plain)?.tags).toEqual([]);
});

test('F4 nom de 50 caractères accepté, 51 et vide refusés', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('liste'));
  const taskId = await createTask(page, listId, { title: label('tâche') });
  const fifty = label('e').padEnd(50, 'z');
  await addTag(page, taskId, fifty);
  await submitTag(page, taskId, 'w'.repeat(51));
  await submitTag(page, taskId, '');
  expect((await taskTags(page, taskId)).map((t) => t.text)).toEqual([fifty]);
});

test('F4 vingt étiquettes au plus par tâche', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('liste'));
  const taskId = await createTask(page, listId, { title: label('tâche') });
  const stem = label('n');
  for (let i = 1; i <= 20; i++) await submitTag(page, taskId, `${stem}-${i}`);
  expect(await taskTags(page, taskId), 'vingt étiquettes acceptées').toHaveLength(20);
  await submitTag(page, taskId, `${stem}-21`);
  expect(await taskTags(page, taskId), 'la vingt et unième est refusée').toHaveLength(20);
  await expect(tid(page, 'task-tag')).toHaveCount(20);
});
