import { test, expect, realClock } from '../lib/fixtures';
import { bookByPage, cancelByPage, confirmByPage, expectApiError, expectFormError, submitBooking } from '../lib/app';
import { CODE, SVC } from '../lib/dataset';
import { HOUR, REF, REF_MS, iso } from '../lib/env';
import { clearOutbox, outbox, setClock, testCall } from '../lib/testapi';

test.afterAll(realClock);

const MAIL_KEYS = ['body', 'booking_id', 'id', 'kind', 'sent_at', 'subject', 'to'];

test('F8 booking_created : destinataire, réservation, corps avec prestation, début et total', async ({ client, slots, data }) => {
  const me = await client();
  const api = await me.api();
  const b = slots.block(45);
  await clearOutbox();
  const booking = await api.mustBook({ service_id: SVC.vidange, staff_id: b.staffId, start: b.at(), code: CODE.valid });

  const mails = await outbox();
  expect(mails, 'un seul e-mail').toHaveLength(1);
  const mail = mails[0];
  expect(Object.keys(mail).sort(), 'forme exacte d\'un e-mail').toEqual(MAIL_KEYS);
  expect(mail).toMatchObject({ kind: 'booking_created', to: me.email, booking_id: booking.id, sent_at: REF });
  expect(Number.isInteger(mail.id)).toBe(true);
  expect(mail.subject, 'sujet non vide').toMatch(/\S/);
  expect(mail.body).toContain(data.service(SVC.vidange).name);
  expect(mail.body).toContain(b.at());
  expect(mail.body, 'total au format des montants').toContain('14,92 €');
});

test('F8 booking_created : total de 10000,00 € sans séparateur de milliers', async ({ client, slots }) => {
  const api = await (await client()).api();
  const d = slots.day();
  await clearOutbox();
  await api.mustBook({ service_id: SVC.montage, staff_id: d.staffId, start: d.at('09:00') });
  const mails = await outbox();
  expect(mails.map((m) => m.kind)).toEqual(['booking_created']);
  expect(mails[0].body).toContain('10000,00 €');
});

test('F8 booking_confirmed : au client, que la confirmation vienne de lui ou du personnel', async ({ client, staff, slots, data }) => {
  const me = await client();
  const api = await me.api();
  const s = await (await staff()).api();
  const b = slots.block(30);
  const mine = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const theirs = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15) });
  await clearOutbox();
  await api.mustConfirm(mine.id);
  await s.mustConfirm(theirs.id);

  const mails = await outbox();
  expect(mails.map((m) => [m.kind, m.to, m.booking_id])).toEqual([
    ['booking_confirmed', me.email, mine.id],
    ['booking_confirmed', me.email, theirs.id],
  ]);
  for (const [mail, start] of [[mails[0], b.at()], [mails[1], b.at(15)]] as const) {
    expect(Object.keys(mail).sort()).toEqual(MAIL_KEYS);
    expect(mail.subject).toMatch(/\S/);
    expect(mail.body).toContain(data.service(SVC.diagnostic).name);
    expect(mail.body).toContain(start);
    expect(mail.sent_at).toBe(REF);
  }
});

test('F8 booking_cancelled : au client, avec le motif client ou staff', async ({ client, staff, slots, data }) => {
  const me = await client();
  const api = await me.api();
  const s = await (await staff()).api();
  const b = slots.block(90);
  const mine = await api.mustBook({ service_id: SVC.vidange, staff_id: b.staffId, start: b.at() });
  const theirs = await api.mustBook({ service_id: SVC.vidange, staff_id: b.staffId, start: b.at(45) });
  await clearOutbox();
  await api.mustCancel(mine.id);
  await s.mustCancel(theirs.id);

  const mails = await outbox();
  expect(mails.map((m) => [m.kind, m.to, m.booking_id])).toEqual([
    ['booking_cancelled', me.email, mine.id],
    ['booking_cancelled', me.email, theirs.id],
  ]);
  expect(mails[0].body).toContain(data.service(SVC.vidange).name);
  expect(mails[0].body).toContain(b.at());
  expect(mails[0].body, 'motif client').toContain('client');
  expect(mails[1].body).toContain(b.at(45));
  expect(mails[1].body, 'motif staff').toContain('staff');
});

test('F8 les pages envoient les mêmes e-mails que l\'API', async ({ client, staff, slots }) => {
  const me = await client();
  const s = await staff();
  const b = slots.block(45);
  await clearOutbox();
  const id = await bookByPage(me.page, SVC.vidange, b.staffId, b.at());
  await confirmByPage(s.page, id);
  await cancelByPage(me.page, id);
  expect((await outbox()).map((m) => [m.kind, m.to, m.booking_id])).toEqual([
    ['booking_created', me.email, id],
    ['booking_confirmed', me.email, id],
    ['booking_cancelled', me.email, id],
  ]);
});

test('F8 ordre d\'envoi, identifiants croissants, sent_at selon l\'horloge', async ({ client, slots }) => {
  const api = await (await client()).api();
  const b = slots.block(15);
  await clearOutbox();
  const booking = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  await setClock(REF_MS + HOUR);
  await api.mustConfirm(booking.id);
  // L'horloge peut reculer : sent_at la suit, l'ordre de la boîte reste celui de l'envoi.
  await setClock(REF_MS + 30 * 60_000);
  await api.mustCancel(booking.id);

  const mails = await outbox();
  expect(mails.map((m) => m.kind)).toEqual(['booking_created', 'booking_confirmed', 'booking_cancelled']);
  expect(mails.map((m) => m.sent_at)).toEqual([REF, iso(REF_MS + HOUR), iso(REF_MS + 30 * 60_000)]);
  expect(mails[0].id < mails[1].id && mails[1].id < mails[2].id, 'identifiants croissants avec l\'ordre d\'envoi').toBe(true);
});

test('F8 DELETE /_test/outbox vide la boîte et rend le nombre d\'e-mails supprimés', async ({ client, slots }) => {
  const api = await (await client()).api();
  const b = slots.block(30);
  await clearOutbox();
  const first = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15) });
  await api.mustConfirm(first.id);
  expect(await outbox()).toHaveLength(3);

  const res = await testCall('DELETE', '/_test/outbox');
  expect(res.status).toBe(200);
  expect(res.headers.get('content-type') ?? '').toContain('application/json');
  expect(await res.json()).toEqual({ deleted: 3 });
  const empty = await testCall('GET', '/_test/outbox');
  expect(await empty.json()).toEqual({ rows: [] });
  expect(await clearOutbox(), 'boîte déjà vide').toBe(0);
});

test('F8 une action refusée n\'envoie rien', async ({ client, slots }) => {
  const me = await client();
  const api = await me.api();
  const other = await (await client('autre')).api();
  const b = slots.block(60);
  const booking = await api.mustBook({ service_id: SVC.conseil, staff_id: b.staffId, start: b.at() });
  await api.mustConfirm(booking.id);
  await clearOutbox();

  await expectApiError(await other.create({ service_id: SVC.conseil, staff_id: b.staffId, start: b.at() }), 409, 'slot_taken');
  await expectApiError(await api.create({ service_id: SVC.conseil, staff_id: b.staffId, start: b.at(30), code: CODE.expired }), 400, 'invalid_code');
  await expectApiError(await api.confirm(booking.id), 409, 'invalid_state');
  await submitBooking(me.page, SVC.conseil, b.staffId, b.at());
  await expectFormError(me.page);
  expect(await outbox()).toEqual([]);
});
