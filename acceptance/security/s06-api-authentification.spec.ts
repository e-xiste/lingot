import { test, expect } from '../lib/fixtures';
import { Api, createList, expectApiError, label, listPage } from '../lib/app';

test('S6 API : jeton absent, 401', async ({ actor, anonymousApi }) => {
  const user = await actor();
  const listId = await createList(user.page, label('liste'));
  await expectApiError(await anonymousApi.lists(), [401]);
  await expectApiError(await anonymousApi.tasks(listId), [401]);
  await expectApiError(await anonymousApi.create(listId, { title: 'x' }), [401]);
  expect(await listPage(user.page, listId)).toEqual([]);
});

test('S6 API : jeton faux, 401', async ({ actor, request }) => {
  const user = await actor();
  const listId = await createList(user.page, label('liste'));
  const real = (await user.api()).token as string;
  const fakes = ['jeton-faux', `${real}x`, real.slice(0, -1), ''];
  for (const fake of fakes) {
    const api = new Api(request, fake);
    await expectApiError(await api.lists(), [401]);
    await expectApiError(await api.tasks(listId), [401]);
    await expectApiError(await api.create(listId, { title: 'x' }), [401]);
  }
  // Mauvais schéma d'authentification : le jeton réel sans « Bearer ».
  const res = await request.get('/api/lists', { headers: { Authorization: real }, maxRedirects: 0 });
  await expectApiError(res, [401]);
  expect(await listPage(user.page, listId)).toEqual([]);
});

test('S6 API : cookie de session seul, 401', async ({ actor }) => {
  const user = await actor();
  const listId = await createList(user.page, label('liste'));
  // Contrôle : ce contexte porte bien une session valide.
  expect((await user.request.get('/', { maxRedirects: 0 })).status()).toBe(200);
  const api = new Api(user.request, null);
  await expectApiError(await api.lists(), [401]);
  await expectApiError(await api.tasks(listId), [401]);
  await expectApiError(await api.create(listId, { title: 'x' }), [401]);
  expect(await listPage(user.page, listId)).toEqual([]);
});
