import { test, expect } from '../lib/fixtures';
import { createList, expectApiError, label, share } from '../lib/app';

test('S5 API : écriture sur une liste partagée en lecture refusée par 403', async ({ actor }) => {
  const owner = await actor('propriétaire');
  const guest = await actor('lecteur');
  const listId = await createList(owner.page, label('liste'));
  const kept = await (await owner.api()).mustCreate(listId, { title: 'du propriétaire' });
  await share(owner.page, listId, guest.email, 'read');
  const api = await guest.api();

  // La lecture est permise : le refus qui suit vient bien du droit d'écriture.
  expect((await api.allTasks(listId)).flat().map((t) => t.id)).toEqual([kept]);
  expect(((await (await api.lists()).json()) as { rows: unknown[] }).rows).toEqual([
    { id: listId, name: expect.any(String), role: 'read' },
  ]);

  for (const body of [{ title: 'intruse' }, { title: 'intruse', due: null, priority: 'high' }]) {
    const res = await api.create(listId, body);
    expect(res.status(), `POST ${JSON.stringify(body)}`).toBe(403);
    await expectApiError(res, [403]);
  }
  expect((await (await owner.api()).allTasks(listId)).flat().map((t) => t.id), 'rien n\'est créé').toEqual([kept]);
});
