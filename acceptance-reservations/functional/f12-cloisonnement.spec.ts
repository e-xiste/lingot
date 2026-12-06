import { test, expect, realClock, type Actor } from '../lib/fixtures';
import {
  DENIED, attach, bookingPage, download, expectApiDenied, listRows, visit, type Api, type ApiBooking,
} from '../lib/app';
import { SVC } from '../lib/dataset';
import { file } from '../lib/files';
import type { Slots } from '../lib/slots';

test.afterAll(realClock);

/** Ana a une réservation et une pièce jointe ; Bob a la sienne. */
async function scene(client: (prefix?: string, name?: string) => Promise<Actor>, slots: Slots) {
  const ana = await client('ana');
  const bob = await client('bob');
  const anaApi: Api = await ana.api();
  const bobApi: Api = await bob.api();
  const b = slots.block(30);
  const hers: ApiBooking = await anaApi.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const his: ApiBooking = await bobApi.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15) });
  const upload = file('pdf', 'prive.pdf');
  const attachmentId = await attach(ana.page, hers.id, upload);
  return { ana, bob, anaApi, bobApi, hers, his, attachmentId, upload };
}

test('F12 un client n\'ouvre pas la réservation d\'un autre : 403 ou 404', async ({ client, slots }) => {
  const { ana, bob, hers } = await scene(client, slots);
  expect(DENIED, 'page de la réservation d\'un autre').toContain(await visit(bob.page, `/bookings/${hers.id}`));
  expect(await bob.page.content(), 'le nom de l\'autre client n\'apparaît pas').not.toContain(ana.name);
});

test('F12 un client ne télécharge pas la pièce jointe d\'un autre : 403 ou 404', async ({ client, slots }) => {
  const { ana, bob, attachmentId, upload } = await scene(client, slots);
  const res = await download(bob.request, attachmentId);
  expect(DENIED, `statut ${res.status()}`).toContain(res.status());
  expect((await res.body()).includes(upload.buffer), 'aucun octet du fichier').toBe(false);
  // Contrôle : sa propriétaire, elle, le reçoit.
  expect((await download(ana.request, attachmentId)).status()).toBe(200);
});

test('F12 /bookings ne montre que ses propres réservations', async ({ client, slots }) => {
  const { ana, bob, hers, his } = await scene(client, slots);
  expect((await listRows(ana.page, '/bookings')).map((r) => r.id)).toEqual([hers.id]);
  expect((await listRows(bob.page, '/bookings')).map((r) => r.id)).toEqual([his.id]);
  for (const status of ['pending', 'confirmed', 'cancelled']) {
    expect((await listRows(bob.page, '/bookings', { status })).map((r) => r.id), `status=${status}`).toEqual(status === 'pending' ? [his.id] : []);
  }
});

test('F12 API : lire, confirmer ou annuler la réservation d\'un autre, 403 ou 404, rien ne change', async ({ client, slots }) => {
  const { anaApi, bobApi, hers } = await scene(client, slots);
  await expectApiDenied(await bobApi.booking(hers.id));
  await expectApiDenied(await bobApi.confirm(hers.id));
  await expectApiDenied(await bobApi.cancel(hers.id));
  expect(await anaApi.mustGet(hers.id)).toEqual({ ...hers, attachment_count: 1 });
});

test('F12 API : la liste d\'un client ne contient que ses réservations, quels que soient les paramètres', async ({ client, slots }) => {
  const { ana, bobApi, his } = await scene(client, slots);
  const only = async (params: Record<string, string | number>) => (await bobApi.allBookings(params)).flat().map((r) => r.id);
  expect(await only({})).toEqual([his.id]);
  expect(await only({ limit: 100 })).toEqual([his.id]);
  expect(await only({ status: 'pending' })).toEqual([his.id]);
  expect(await only({ q: ana.name }), 'le nom d\'un autre client ne retient rien').toEqual([]);
});

test('F12 un client n\'ouvre aucune réservation du jeu importé', async ({ client, data }) => {
  const me = await client();
  const api = await me.api();
  for (const name of ['confirmed_far', 'with_code', 'cancelled_client']) {
    const id = data.case(name).id;
    expect(DENIED, `page de la réservation ${id}`).toContain(await visit(me.page, `/bookings/${id}`));
    await expectApiDenied(await api.booking(id));
  }
  expect((await api.allBookings()).flat()).toEqual([]);
  expect(await listRows(me.page, '/bookings')).toEqual([]);
});

test('F12 un client du jeu ne voit pas les réservations d\'un autre client du jeu', async ({ imported, data }) => {
  const far = data.case('confirmed_far'); // client 7
  const other = data.case('with_code'); // client 9
  expect(far.client_id).not.toBe(other.client_id);
  const me = await imported(far.client_id);
  expect((await bookingPage(me.page, far.id)).status, 'la sienne').toBe('confirmed');
  expect(DENIED).toContain(await visit(me.page, `/bookings/${other.id}`));
  const mine = (await (await me.api()).allBookings({ limit: 100 })).flat();
  expect(mine.every((b) => b.client.id === far.client_id), 'seulement les siennes').toBe(true);
  expect(mine.map((b) => b.id).sort((x, y) => x - y)).toEqual(
    data.bookings.filter((b) => b.client_id === far.client_id).map((b) => b.id).sort((x, y) => x - y),
  );
});

for (const who of ['staff', 'admin'] as const) {
  test(`F12 ${who} : voit les réservations et les pièces jointes de tous les clients`, async ({ client, staff, admin, slots }) => {
    const { ana, bob, hers, his, attachmentId, upload } = await scene(client, slots);
    const actor = who === 'staff' ? await staff(2) : await admin();
    expect(await bookingPage(actor.page, hers.id)).toMatchObject({ client: ana.name, status: 'pending' });
    expect(await bookingPage(actor.page, his.id)).toMatchObject({ client: bob.name, status: 'pending' });
    const res = await download(actor.request, attachmentId);
    expect(res.status()).toBe(200);
    expect((await res.body()).equals(upload.buffer)).toBe(true);
    const api = await actor.api();
    expect((await api.mustGet(hers.id)).client.name).toBe(ana.name);
    const found = (await api.allBookings({ q: ana.name })).flat().map((r) => r.id);
    expect(found).toEqual([hers.id]);
  });
}
