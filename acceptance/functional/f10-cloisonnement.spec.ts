import { test, expect } from '../lib/fixtures';
import {
  DENIED, addTag, createList, createTask, dashboard, expectApiError, findTask, label, listPage, open,
  scrapeTasks, taskRow, tid, type Api,
} from '../lib/app';
import { day } from '../lib/env';
import { readForm, replayForm, withSecretsFrom, type FormSnapshot } from '../lib/forms';
import type { Actor } from '../lib/fixtures';

/** Une liste privée d'Alice (une tâche en retard, étiquetée) et un second utilisateur sans accès. */
async function scene(actor: (prefix?: string) => Promise<Actor>) {
  const alice = await actor('alice');
  const bob = await actor('bob');
  const secret = label('SECRET');
  const listName = `${secret}-liste`;
  const listId = await createList(alice.page, listName);
  const taskId = await createTask(alice.page, listId, { title: `${secret}-tâche`, due: day(-1) });
  const tagId = await addTag(alice.page, taskId, `${secret}-tag`.slice(0, 50));
  return { alice, bob, secret, listId, taskId, tagId };
}

test('F10 un second utilisateur reçoit 403 ou 404 sur les pages d\'une liste non partagée', async ({ actor }) => {
  const { bob, secret, listId, taskId, tagId } = await scene(actor);
  const paths = [
    `/lists/${listId}`,
    `/lists/${listId}?done=false`,
    `/lists/${listId}?tag_id=${tagId}`,
    `/lists/${listId}/share`,
    `/tasks/${taskId}`,
  ];
  for (const path of paths) {
    const res = await bob.request.get(path, { maxRedirects: 0 });
    expect(DENIED, `GET ${path} : statut ${res.status()}`).toContain(res.status());
    expect(await res.text(), `GET ${path} : aucune donnée de la liste`).not.toContain(secret);
  }
});

test('F10 un second utilisateur reçoit 403 ou 404 sur les trois appels d\'API d\'une liste non partagée', async ({ actor }) => {
  const { alice, bob, secret, listId, taskId } = await scene(actor);
  const api: Api = await bob.api();

  const lists = await api.lists();
  expect(lists.status()).toBe(200);
  expect(await lists.json(), 'la liste n\'est pas dans /api/lists').toEqual({ rows: [], next_cursor: null });

  const read = await api.tasks(listId);
  await expectApiError(read, DENIED);
  expect(await read.text()).not.toContain(secret);

  await expectApiError(await api.create(listId, { title: 'intrus' }), DENIED);
  expect((await listPage(alice.page, listId)).map((r) => r.id), 'rien n\'est créé').toEqual([taskId]);
});

test('F10 la liste n\'apparaît ni au tableau de bord ni dans /api/lists ni dans /today', async ({ actor }) => {
  const { alice, bob, secret, taskId } = await scene(actor);
  // Chez Alice, la tâche en retard est bien dans /today : le test n'est pas vide.
  await open(alice.page, '/today');
  expect((await scrapeTasks(alice.page)).map((r) => r.id)).toEqual([taskId]);

  const own = await createList(bob.page, label('à bob'));
  expect((await dashboard(bob.page)).map((r) => r.id)).toEqual([own]);
  expect(await bob.page.content()).not.toContain(secret);

  const lists = await (await bob.api()).lists();
  expect(((await lists.json()) as { rows: { id: number }[] }).rows.map((r) => r.id)).toEqual([own]);

  await open(bob.page, '/today');
  expect(await scrapeTasks(bob.page)).toEqual([]);
  expect(await bob.page.content()).not.toContain(secret);
});

test('F10 écritures forgées par un utilisateur sans accès : rien n\'est modifié', async ({ actor }) => {
  const { alice, bob, secret, listId, taskId } = await scene(actor);
  // Le jeton anti-CSRF de Bob, pris dans un de ses propres formulaires.
  await open(bob.page, '/');
  const bobForm = await readForm(tid(bob.page, 'new-list-submit'));

  await open(alice.page, `/lists/${listId}`);
  const row = taskRow(alice.page, taskId);
  const forms: { what: string; form: FormSnapshot; values?: Record<string, string> }[] = [
    { what: 'terminer', form: await readForm(tid(row, 'task-toggle')) },
    { what: 'supprimer', form: await readForm(tid(row, 'task-delete')) },
    { what: 'créer', form: await readForm(tid(alice.page, 'new-task-submit')), values: { 'new-task-title': 'intrus' } },
    { what: 'renommer', form: await readForm(tid(alice.page, 'rename-list-submit')), values: { 'rename-list-name': 'piratée' } },
    { what: 'supprimer la liste', form: await readForm(tid(alice.page, 'delete-list')) },
  ];
  await open(alice.page, `/tasks/${taskId}`);
  forms.push({ what: 'modifier', form: await readForm(tid(alice.page, 'edit-submit')), values: { 'edit-title': 'piratée' } });

  // Chaque formulaire d'Alice est rejoué avec les cookies de Bob : avec le jeton de Bob, puis tel quel.
  for (const { form, values } of forms) {
    for (const forged of [withSecretsFrom(form, bobForm), form]) await replayForm(bob.request, forged, { values });
  }

  const rows = await listPage(alice.page, listId);
  expect(rows, 'la liste d\'Alice est intacte').toEqual([
    expect.objectContaining({ id: taskId, title: `${secret}-tâche`, done: 'false' }),
  ]);
  await expect(tid(alice.page, 'list-name')).toHaveText(`${secret}-liste`);
  expect(await findTask(alice.page, listId, taskId)).toBeDefined();
});
