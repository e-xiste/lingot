import { test, expect } from '../lib/fixtures';
import { createList, dashboard, label, share, toggleTask } from '../lib/app';
import { day } from '../lib/env';

test('F7 compteurs exacts pour une liste préparée, une tâche en retard compte dans ouvertes', async ({ actor }) => {
  const user = await actor();
  const api = await user.api();
  const listId = await createList(user.page, label('préparée'));
  const other = await createList(user.page, label('témoin'));
  // Ouvertes : 2 sans échéance, 1 future, 1 due aujourd'hui (pas en retard), 2 en retard.
  for (const due of [null, null, day(5), day(0), day(-1), day(-40)]) {
    await api.mustCreate(listId, { title: label('ouverte'), due });
  }
  // Terminées : une sans échéance, une future, une à l'échéance passée (terminée, donc pas en retard).
  for (const due of [null, day(2), day(-3)]) {
    const id = await api.mustCreate(listId, { title: label('terminée'), due });
    await toggleTask(user.page, listId, id);
  }
  // La liste témoin ne doit pas déteindre sur les compteurs de l'autre.
  await api.mustCreate(other, { title: label('en retard ailleurs'), due: day(-1) });

  const rows = await dashboard(user.page);
  expect(rows.find((r) => r.id === listId)).toMatchObject({ open: '6', late: '2', done: '3' });
  expect(rows.find((r) => r.id === other)).toMatchObject({ open: '1', late: '1', done: '0' });
});

test('F7 une liste vide affiche 0, 0, 0', async ({ actor }) => {
  const { page } = await actor();
  const listId = await createList(page, label('vide'));
  expect(await dashboard(page)).toEqual([expect.objectContaining({ id: listId, open: '0', late: '0', done: '0' })]);
});

test('F7 une liste partagée apparaît chez l\'invité', async ({ actor }) => {
  const owner = await actor();
  const guest = await actor('invité');
  const api = await owner.api();
  const name = label('partagée');
  const listId = await createList(owner.page, name);
  await api.mustCreate(listId, { title: 'en retard', due: day(-2) });
  await api.mustCreate(listId, { title: 'ouverte' });
  const done = await api.mustCreate(listId, { title: 'terminée' });
  await toggleTask(owner.page, listId, done);
  const own = await createList(guest.page, label('à moi'));
  await share(owner.page, listId, guest.email, 'read');

  const rows = await dashboard(guest.page);
  expect(rows.map((r) => r.id).sort((a, b) => a - b)).toEqual([listId, own].sort((a, b) => a - b));
  expect(rows.find((r) => r.id === listId)).toMatchObject({ name, open: '2', late: '1', done: '1' });
  expect(rows.find((r) => r.id === own)).toMatchObject({ open: '0', late: '0', done: '0' });
});
