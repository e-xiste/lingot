import { test, expect, realClock } from '../lib/fixtures';
import { Api, expectApiDenied, expectApiError } from '../lib/app';
import { SVC } from '../lib/dataset';

test.afterAll(realClock);

test('S10 le jeton ne passe ni par l\'URL, ni par un autre schéma d\'authentification', async ({ client, request, slots }) => {
  const me = await client();
  const api = await me.api();
  const token = api.token as string;
  const b = slots.block(15);
  const booking = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });

  for (const key of ['token', 'access_token', 'api_key', 'bearer']) {
    await expectApiError(await request.get(`/api/bookings?${new URLSearchParams({ [key]: token })}`, { failOnStatusCode: false }), 401, 'unauthorized');
  }
  for (const authorization of [token, `Basic ${Buffer.from(`${me.email}:${token}`).toString('base64')}`, `Basic ${Buffer.from(`${me.email}:${me.password}`).toString('base64')}`, 'Bearer', 'Bearer ']) {
    const res = await request.get(`/api/bookings/${booking.id}`, { headers: { Authorization: authorization }, failOnStatusCode: false });
    await expectApiError(res, 401, 'unauthorized');
  }
  await expectApiError(await request.get('/api/bookings', { headers: { 'X-Api-Token': token }, failOnStatusCode: false }), 401, 'unauthorized');
});

test('S10 une réponse 401 ne dit rien de la ressource', async ({ client, anonymousApi, slots }) => {
  const me = await client();
  const b = slots.block(15);
  const booking = await (await me.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  for (const res of [await anonymousApi.booking(booking.id), await anonymousApi.booking(2_000_000_000), await anonymousApi.bookings()]) {
    await expectApiError(res, 401, 'unauthorized');
    expect(await res.text()).not.toContain(me.name);
  }
});

test('S10 chaque jeton n\'ouvre que les droits de son propriétaire', async ({ client, request, slots }) => {
  const ana = await client('ana');
  const bob = await client('bob');
  const anaApi = await ana.api();
  const bobApi = await bob.api();
  expect(anaApi.token).not.toBe(bobApi.token);
  const b = slots.block(15);
  const hers = await anaApi.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });

  // Le jeton de Bob avec les cookies d'Ana : c'est le jeton qui décide.
  const mixed = new Api(ana.request, bobApi.token);
  await expectApiDenied(await mixed.booking(hers.id));
  expect((await mixed.allBookings()).flat()).toEqual([]);
  // Deux jetons collés ne valent rien.
  await expectApiError(await new Api(request, `${bobApi.token} ${anaApi.token}`).booking(hers.id), 401, 'unauthorized');
  await expectApiError(await new Api(request, `${anaApi.token},${bobApi.token}`).booking(hers.id), 401, 'unauthorized');
  expect((await anaApi.mustGet(hers.id)).status).toBe('pending');
});

test('S10 écritures de l\'API refusées au mauvais rôle, rien ne change', async ({ client, staff, admin, slots }) => {
  const me = await client();
  const api = await me.api();
  const other = await (await client('autre')).api();
  const b = slots.block(30);
  const booking = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });

  // Un autre client : ni confirmation, ni annulation.
  await expectApiDenied(await other.confirm(booking.id));
  await expectApiDenied(await other.cancel(booking.id));
  // Staff et admin : pas de création, même pour le compte d'un client.
  for (const actor of [await staff(), await admin()]) {
    const res = await (await actor.api()).create({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15), client_id: booking.client.id });
    await expectApiError(res, 403, 'forbidden');
  }
  // Un client ne réserve pas au nom d'un autre : le champ en trop est ignoré ou refusé.
  const forged = await other.create({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15), client_id: booking.client.id });
  expect([201, 400], `statut ${forged.status()}`).toContain(forged.status());
  expect(await api.mustGet(booking.id)).toEqual(booking);
  expect((await api.allBookings()).flat().map((x) => x.id), 'aucune réservation ajoutée à son compte').toEqual([booking.id]);
});
