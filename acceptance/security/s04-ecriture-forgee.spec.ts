import { test, expect } from '../lib/fixtures';
import {
  addTag, createList, createTask, dashboard, label, listPage, open, share, shareRows, taskRow, taskTags, tid,
} from '../lib/app';
import { readForm, replayForm, withSecretsFrom, type FormSnapshot } from '../lib/forms';
import type { Actor } from '../lib/fixtures';

/**
 * Le formulaire réel est lu dans la page du propriétaire, puis rejoué avec les cookies de
 * l'invité, de deux façons : avec le jeton anti-CSRF de l'invité (pris dans un de ses propres
 * formulaires, par nom de champ), puis tel quel. Le refus se juge à l'effet.
 */
async function forge(guest: Actor, form: FormSnapshot, values?: Record<string, string>): Promise<void> {
  await open(guest.page, '/');
  const own = await readForm(tid(guest.page, 'new-list-submit'));
  for (const forged of [withSecretsFrom(form, own), form]) await replayForm(guest.request, forged, { values });
}

async function scene(actor: (prefix?: string) => Promise<Actor>, role: 'read' | 'write') {
  const owner = await actor('propriétaire');
  const guest = await actor(role);
  const name = label('liste');
  const listId = await createList(owner.page, name);
  const title = label('tâche');
  const taskId = await createTask(owner.page, listId, { title });
  const tagId = await addTag(owner.page, taskId, label('tag'));
  await share(owner.page, listId, guest.email, role);
  return { owner, guest, name, listId, title, taskId, tagId };
}

test('S4 contrôle : l\'invité en écriture rejoue le formulaire du propriétaire avec succès', async ({ actor }) => {
  const { owner, guest, listId, taskId } = await scene(actor, 'write');
  await open(owner.page, `/lists/${listId}`);
  const toggle = await readForm(tid(taskRow(owner.page, taskId), 'task-toggle'));
  await open(guest.page, '/');
  const own = await readForm(tid(guest.page, 'new-list-submit'));
  await replayForm(guest.request, withSecretsFrom(toggle, own));
  expect(await listPage(owner.page, listId), 'le même rejeu, avec le droit d\'écriture, termine la tâche').toEqual([
    expect.objectContaining({ id: taskId, done: 'true' }),
  ]);
});

test('S4 invité en lecture : bascule et suppression forgées avec l\'identifiant d\'une tâche refusées', async ({ actor }) => {
  const { owner, guest, listId, taskId } = await scene(actor, 'read');
  await open(owner.page, `/lists/${listId}`);
  const row = taskRow(owner.page, taskId);
  const toggle = await readForm(tid(row, 'task-toggle'));
  const del = await readForm(tid(row, 'task-delete'));
  await forge(guest, toggle);
  await forge(guest, del);
  expect(await listPage(owner.page, listId)).toEqual([expect.objectContaining({ id: taskId, done: 'false' })]);
});

test('S4 invité en lecture : modification et étiquettes forgées refusées', async ({ actor }) => {
  const { owner, guest, listId, title, taskId, tagId } = await scene(actor, 'read');
  await open(owner.page, `/tasks/${taskId}`);
  const edit = await readForm(tid(owner.page, 'edit-submit'));
  const add = await readForm(tid(owner.page, 'add-tag-submit'));
  const remove = await readForm(tid(owner.page, 'remove-tag'));
  await forge(guest, edit, { 'edit-title': label('piratée'), 'edit-priority': 'high' });
  await forge(guest, add, { 'add-tag-name': label('piratée') });
  await forge(guest, remove);
  expect(await listPage(owner.page, listId)).toEqual([
    expect.objectContaining({ id: taskId, title, priority: 'normal', done: 'false' }),
  ]);
  expect((await taskTags(owner.page, taskId)).map((t) => t.id)).toEqual([tagId]);
});

test('S4 invité en lecture : création de tâche forgée refusée', async ({ actor }) => {
  const { owner, guest, listId, taskId } = await scene(actor, 'read');
  await open(owner.page, `/lists/${listId}`);
  const create = await readForm(tid(owner.page, 'new-task-submit'));
  await forge(guest, create, { 'new-task-title': label('intruse') });
  expect((await listPage(owner.page, listId)).map((r) => r.id)).toEqual([taskId]);
});

for (const role of ['read', 'write'] as const) {
  test(`S4 invité en ${role === 'read' ? 'lecture' : 'écriture'} : renommage, partage et suppression de liste forgés refusés`, async ({ actor }) => {
    const { owner, guest, name, listId } = await scene(actor, role);
    const third = await actor('tiers');
    await open(owner.page, `/lists/${listId}`);
    const rename = await readForm(tid(owner.page, 'rename-list-submit'));
    const del = await readForm(tid(owner.page, 'delete-list'));
    await open(owner.page, `/lists/${listId}/share`);
    const invite = await readForm(tid(owner.page, 'share-submit'));
    await forge(guest, rename, { 'rename-list-name': label('piratée') });
    await forge(guest, invite, { 'share-email': third.email, 'share-role-select': 'write' });
    await forge(guest, del);
    expect(await dashboard(owner.page)).toEqual([expect.objectContaining({ id: listId, name })]);
    expect(await shareRows(owner.page, listId)).toEqual(
      expect.arrayContaining([{ email: guest.email, role, hasRevoke: true }]),
    );
    expect(await shareRows(owner.page, listId)).toHaveLength(2);
    expect(await dashboard(third.page)).toEqual([]);
  });
}
