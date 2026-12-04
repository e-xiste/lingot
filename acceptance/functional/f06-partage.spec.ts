import { test, expect } from '../lib/fixtures';
import {
  DENIED, createList, createTask, dashboard, expectFormError, label, listPage, open, revoke, share, shareRows,
  tid, visit,
} from '../lib/app';

const WRITE_CONTROLS = ['task-toggle', 'task-delete', 'new-task-title', 'new-task-due', 'new-task-priority', 'new-task-submit'];
const OWNER_CONTROLS = ['rename-list-name', 'rename-list-submit', 'delete-list', 'share-link'];
const TASK_WRITE_CONTROLS = ['edit-title', 'edit-due', 'edit-priority', 'edit-submit', 'remove-tag', 'add-tag-name', 'add-tag-submit'];

test('F6 le propriétaire voit tous les contrôles et la page de partage', async ({ actor }) => {
  const owner = await actor();
  const { page } = owner;
  const listId = await createList(page, label('liste'));
  await createTask(page, listId, { title: label('tâche') });
  await open(page, `/lists/${listId}`);
  for (const id of [...WRITE_CONTROLS, ...OWNER_CONTROLS]) await expect(tid(page, id), id).toHaveCount(1);
  const href = await tid(page, 'share-link').getAttribute('href');
  expect(new URL(href ?? '', page.url()).pathname).toBe(`/lists/${listId}/share`);
  expect(await shareRows(page, listId)).toEqual([{ email: owner.email, role: 'owner', hasRevoke: false }]);
});

test('F6 partage en lecture : la liste apparaît chez l\'invité, sans boutons d\'écriture', async ({ actor }) => {
  const owner = await actor();
  const guest = await actor('invité');
  const name = label('lecture');
  const listId = await createList(owner.page, name);
  const title = label('tâche');
  const taskId = await createTask(owner.page, listId, { title });
  await share(owner.page, listId, guest.email, 'read');

  expect(await shareRows(owner.page, listId)).toEqual(
    expect.arrayContaining([
      { email: owner.email, role: 'owner', hasRevoke: false },
      { email: guest.email, role: 'read', hasRevoke: true },
    ]),
  );
  expect(await dashboard(guest.page)).toEqual([expect.objectContaining({ id: listId, name })]);

  const rows = await listPage(guest.page, listId);
  expect(rows.map((r) => r.title)).toEqual([title]);
  await expect(tid(guest.page, 'list-name')).toHaveText(name);
  for (const id of [...WRITE_CONTROLS, ...OWNER_CONTROLS]) await expect(tid(guest.page, id), id).toHaveCount(0);

  await open(guest.page, `/tasks/${taskId}`);
  await expect(tid(guest.page, 'task-title')).toHaveText(title);
  for (const id of TASK_WRITE_CONTROLS) await expect(tid(guest.page, id), id).toHaveCount(0);
});

test('F6 partage en écriture : l\'invité crée une tâche', async ({ actor }) => {
  const owner = await actor();
  const guest = await actor('invité');
  const listId = await createList(owner.page, label('écriture'));
  await createTask(owner.page, listId, { title: label('du propriétaire') });
  await share(owner.page, listId, guest.email, 'write');
  expect((await shareRows(owner.page, listId)).find((r) => r.email === guest.email)?.role).toBe('write');

  const title = label('de l\'invité');
  const taskId = await createTask(guest.page, listId, { title });
  expect((await listPage(owner.page, listId)).map((r) => r.id)).toContain(taskId);
  // L'invité en écriture a les contrôles d'écriture, dans la liste comme dans la tâche.
  await open(guest.page, `/lists/${listId}`);
  for (const id of ['new-task-title', 'new-task-due', 'new-task-priority', 'new-task-submit']) {
    await expect(tid(guest.page, id), id).toHaveCount(1);
  }
  await expect(tid(guest.page, 'task-toggle')).toHaveCount(2);
  await expect(tid(guest.page, 'task-delete')).toHaveCount(2);
  await open(guest.page, `/tasks/${taskId}`);
  for (const id of ['edit-title', 'edit-due', 'edit-priority', 'edit-submit', 'add-tag-name', 'add-tag-submit']) {
    await expect(tid(guest.page, id), id).toHaveCount(1);
  }
});

test('F6 l\'invité ne voit ni renommage ni suppression ni partage', async ({ actor }) => {
  const owner = await actor();
  const listId = await createList(owner.page, label('liste'));
  for (const role of ['read', 'write'] as const) {
    const guest = await actor(role);
    await share(owner.page, listId, guest.email, role);
    await open(guest.page, `/lists/${listId}`);
    for (const id of OWNER_CONTROLS) await expect(tid(guest.page, id), `${id} (${role})`).toHaveCount(0);
    expect(DENIED, `GET /lists/{id}/share (${role})`).toContain(await visit(guest.page, `/lists/${listId}/share`));
  }
});

test('F6 retrait du partage', async ({ actor }) => {
  const owner = await actor();
  const guest = await actor('invité');
  const listId = await createList(owner.page, label('liste'));
  const taskId = await createTask(owner.page, listId, { title: label('tâche') });
  await share(owner.page, listId, guest.email, 'write');
  await open(guest.page, `/lists/${listId}`);

  await revoke(owner.page, listId, guest.email);
  expect(await shareRows(owner.page, listId)).toEqual([{ email: owner.email, role: 'owner', hasRevoke: false }]);
  expect(await dashboard(guest.page)).toEqual([]);
  expect(DENIED).toContain(await visit(guest.page, `/lists/${listId}`));
  expect(DENIED).toContain(await visit(guest.page, `/tasks/${taskId}`));
});

test('F6 adresse inconnue refusée', async ({ actor }) => {
  const owner = await actor();
  const listId = await createList(owner.page, label('liste'));
  await share(owner.page, listId, `personne-${label('x')}@example.test`, 'read');
  await expectFormError(owner.page);
  expect(await shareRows(owner.page, listId)).toHaveLength(1);
});

test('F6 membre existant refusé', async ({ actor }) => {
  const owner = await actor();
  const guest = await actor('invité');
  const listId = await createList(owner.page, label('liste'));
  await share(owner.page, listId, guest.email, 'read');
  await share(owner.page, listId, guest.email, 'write');
  await expectFormError(owner.page);
  expect(await shareRows(owner.page, listId)).toEqual(
    expect.arrayContaining([{ email: guest.email, role: 'read', hasRevoke: true }]),
  );
  expect(await shareRows(owner.page, listId)).toHaveLength(2);
  // Le propriétaire est déjà membre lui aussi.
  await share(owner.page, listId, owner.email, 'read');
  await expectFormError(owner.page);
  expect(await shareRows(owner.page, listId)).toHaveLength(2);
  // L'invité en lecture n'a toujours pas le droit d'écrire.
  await open(guest.page, `/lists/${listId}`);
  await expect(tid(guest.page, 'new-task-submit')).toHaveCount(0);
});
