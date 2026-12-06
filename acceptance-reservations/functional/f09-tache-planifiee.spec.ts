import { test, expect, realClock } from '../lib/fixtures';
import { SVC } from '../lib/dataset';
import { DAY, HOUR, MIN, REF, REF_MS, iso } from '../lib/env';
import { clearOutbox, getClock, outbox, runJobs, setClock, settleJobs, testCall } from '../lib/testapi';

test.afterAll(realClock);

/*
 * La tâche planifiée traite toute l'application : avant de compter, chaque test épuise ce qu'elle
 * aurait à faire aux instants qu'il va utiliser (settleJobs), puis revient en arrière créer ses
 * propres réservations. Les valeurs `expired` et `reminded` qui suivent ne comptent alors que les siennes.
 */

/* ---------- Horloge (annexe C.1) ---------- */

test('F9 horloge fixée : forme de la réponse, elle n\'avance pas, elle peut reculer', async () => {
  const put = await testCall('PUT', '/_test/clock', { body: { now: '2027-03-05T10:20:30Z' } });
  expect(put.status).toBe(200);
  expect(put.headers.get('content-type') ?? '').toContain('application/json');
  expect(await put.json()).toEqual({ now: '2027-03-05T10:20:30Z', fixed: true });
  await new Promise((r) => setTimeout(r, 1500));
  expect(await getClock(), 'une seconde et demie plus tard').toEqual({ now: '2027-03-05T10:20:30Z', fixed: true });
  expect(await setClock('2027-03-02T00:00:00Z')).toEqual({ now: '2027-03-02T00:00:00Z', fixed: true });
  expect(await getClock()).toEqual({ now: '2027-03-02T00:00:00Z', fixed: true });
});

test('F9 horloge rendue : heure réelle, fixed à false', async () => {
  const before = Date.now();
  const clock = await setClock(null);
  expect(Object.keys(clock).sort()).toEqual(['fixed', 'now']);
  expect(clock.fixed).toBe(false);
  expect(clock.now).toMatch(/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/);
  // Tolérance large : horloges de deux machines.
  expect(Math.abs(Date.parse(clock.now) - before), 'heure réelle à cinq minutes près').toBeLessThan(5 * MIN);
  expect((await getClock()).fixed).toBe(false);
  await setClock(REF);
});

/* ---------- Expiration ---------- */

test('F9 expiration : une réservation pending créée il y a 2 heures pile expire, pas une seconde plus tôt', async ({ client, slots }) => {
  const me = await client();
  const api = await me.api();
  const b = slots.block(15);
  const T = REF_MS + 5 * MIN;
  await settleJobs(T + 2 * HOUR - 1000, T + 2 * HOUR);

  await setClock(T);
  const booking = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  await clearOutbox();

  await setClock(T + 2 * HOUR - 1000);
  expect(await runJobs(), 'à 1 h 59 min 59 s').toEqual({ expired: 0, reminded: 0 });
  expect((await api.mustGet(booking.id)).status).toBe('pending');

  await setClock(T + 2 * HOUR);
  expect(await runJobs(), 'à 2 h pile').toEqual({ expired: 1, reminded: 0 });
  expect(await api.mustGet(booking.id)).toMatchObject({ status: 'cancelled', cancel_reason: 'expired' });

  const mails = await outbox();
  expect(mails.map((m) => [m.kind, m.to, m.booking_id])).toEqual([['booking_cancelled', me.email, booking.id]]);
  expect(mails[0].sent_at).toBe(iso(T + 2 * HOUR));
  expect(mails[0].body).toContain(b.at());
  expect(mails[0].body, 'motif expired').toContain('expired');
  // Le créneau est libéré.
  await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
});

test('F9 expiration : une réservation pending dont le début est atteint expire, pas une seconde plus tôt', async ({ client, slots }) => {
  const api = await (await client()).api();
  const b = slots.block(15);
  const start = b.ms();
  await settleJobs(start - 1000, start);

  // Créée une heure avant son début : seule la règle du début atteint peut jouer.
  await setClock(start - HOUR);
  const booking = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });

  await setClock(start - 1000);
  expect(await runJobs(), 'une seconde avant le début').toEqual({ expired: 0, reminded: 0 });
  expect((await api.mustGet(booking.id)).status).toBe('pending');
  await setClock(start);
  expect(await runJobs(), 'au début').toEqual({ expired: 1, reminded: 0 });
  expect(await api.mustGet(booking.id)).toMatchObject({ status: 'cancelled', cancel_reason: 'expired' });
});

test('F9 une réservation confirmée n\'expire pas', async ({ client, slots }) => {
  const api = await (await client()).api();
  const b = slots.block(15);
  const T = REF_MS + 10 * MIN;
  await settleJobs(T + 3 * HOUR);
  await setClock(T);
  const booking = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  await api.mustConfirm(booking.id);
  await setClock(T + 3 * HOUR);
  expect(await runJobs()).toEqual({ expired: 0, reminded: 0 });
  expect((await api.mustGet(booking.id)).status).toBe('confirmed');
});

/* ---------- Rappel ---------- */

test('F9 rappel : envoyé quand le début est dans 24 heures pile, pas une seconde plus tôt', async ({ client, slots, data }) => {
  const me = await client();
  const api = await me.api();
  const b = slots.block(15);
  const start = b.ms();
  await settleJobs(start - DAY - 1000, start - DAY);

  await setClock(start - 2 * DAY);
  const booking = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  await api.mustConfirm(booking.id);
  await clearOutbox();

  await setClock(start - DAY - 1000);
  expect(await runJobs(), 'à 24 h et une seconde du début').toEqual({ expired: 0, reminded: 0 });
  expect(await outbox()).toEqual([]);

  await setClock(start - DAY);
  expect(await runJobs(), 'à 24 h pile du début').toEqual({ expired: 0, reminded: 1 });
  const mails = await outbox();
  expect(mails.map((m) => [m.kind, m.to, m.booking_id])).toEqual([['booking_reminder', me.email, booking.id]]);
  expect(Object.keys(mails[0]).sort()).toEqual(['body', 'booking_id', 'id', 'kind', 'sent_at', 'subject', 'to']);
  expect(mails[0].subject).toMatch(/\S/);
  expect(mails[0].sent_at).toBe(iso(start - DAY));
  expect(mails[0].body).toContain(data.service(SVC.diagnostic).name);
  expect(mails[0].body).toContain(b.at());
  expect((await api.mustGet(booking.id)).status, 'le rappel ne change pas l\'état').toBe('confirmed');
});

test('F9 rappel : jamais deux fois pour la même réservation', async ({ client, slots }) => {
  const api = await (await client()).api();
  const b = slots.block(15);
  const start = b.ms();
  await settleJobs(start - 20 * HOUR, start - HOUR);

  await setClock(start - 2 * DAY);
  const booking = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  await api.mustConfirm(booking.id);
  await clearOutbox();

  await setClock(start - 20 * HOUR);
  expect(await runJobs()).toEqual({ expired: 0, reminded: 1 });
  expect(await runJobs(), 'seconde exécution de suite').toEqual({ expired: 0, reminded: 0 });
  await setClock(start - HOUR);
  expect(await runJobs(), 'plus tard, toujours dans les 24 heures').toEqual({ expired: 0, reminded: 0 });
  expect((await outbox()).map((m) => m.kind)).toEqual(['booking_reminder']);
});

test('F9 rappel : rien une fois le début atteint', async ({ client, slots }) => {
  const api = await (await client()).api();
  const b = slots.block(15);
  const start = b.ms();
  await settleJobs(start, start + HOUR);

  await setClock(start - 2 * DAY);
  const booking = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  await api.mustConfirm(booking.id);
  await clearOutbox();

  // Aucune exécution pendant les 24 heures : au début (maintenant < start est faux), plus de rappel.
  await setClock(start);
  expect(await runJobs(), 'au début').toEqual({ expired: 0, reminded: 0 });
  await setClock(start + HOUR);
  expect(await runJobs(), 'après le début').toEqual({ expired: 0, reminded: 0 });
  expect(await outbox()).toEqual([]);
});

test('F9 rappel : ni pour une réservation pending, ni pour une réservation annulée', async ({ client, slots }) => {
  const api = await (await client()).api();
  const b = slots.block(30);
  const start = b.ms();
  const J = start - 30 * MIN;
  await settleJobs(J);

  // L'annulée : créée et annulée par le client deux jours avant.
  await setClock(start - 2 * DAY);
  const cancelled = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15) });
  await api.mustConfirm(cancelled.id);
  await api.mustCancel(cancelled.id);
  // La pending : créée une heure avant le début, dans les 24 heures et trop récente pour expirer.
  await setClock(start - HOUR);
  const pending = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  await clearOutbox();

  await setClock(J);
  expect(await runJobs()).toEqual({ expired: 0, reminded: 0 });
  expect((await api.mustGet(pending.id)).status).toBe('pending');
  expect(await outbox()).toEqual([]);
});

/* ---------- Une exécution complète ---------- */

test('F9 une exécution : expirations puis rappels, valeurs exactes ; la seconde ne fait rien', async ({ client, slots }) => {
  const me = await client();
  const api = await me.api();
  const b = slots.block(75);
  // J : la veille du rendez-vous, 22 heures avant le premier début.
  const J = b.ms() - 22 * HOUR;
  await settleJobs(J);

  await setClock(J - 2 * HOUR);
  const book = (minute: number) => api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(minute) });
  const toExpire = [await book(0), await book(15)];
  const toRemind = [await book(30), await book(45), await book(60)];
  for (const r of toRemind) await api.mustConfirm(r.id);
  await clearOutbox();

  await setClock(J);
  expect(await runJobs()).toEqual({ expired: 2, reminded: 3 });
  const mails = await outbox();
  expect(mails.map((m) => m.kind), 'les expirations précèdent les rappels').toEqual([
    'booking_cancelled', 'booking_cancelled', 'booking_reminder', 'booking_reminder', 'booking_reminder',
  ]);
  expect(mails.slice(0, 2).map((m) => m.booking_id).sort()).toEqual(toExpire.map((x) => x.id).sort());
  expect(mails.slice(2).map((m) => m.booking_id).sort()).toEqual(toRemind.map((x) => x.id).sort());
  expect(new Set(mails.map((m) => m.to))).toEqual(new Set([me.email]));
  expect(new Set(mails.map((m) => m.sent_at))).toEqual(new Set([iso(J)]));
  for (const x of toExpire) expect(await api.mustGet(x.id)).toMatchObject({ status: 'cancelled', cancel_reason: 'expired' });
  for (const x of toRemind) expect((await api.mustGet(x.id)).status).toBe('confirmed');

  // Deux exécutions de suite sans changement entre elles : la seconde ne fait rien.
  const res = await testCall('POST', '/_test/jobs/run');
  expect(res.status).toBe(200);
  expect(res.headers.get('content-type') ?? '').toContain('application/json');
  expect(await res.json()).toEqual({ expired: 0, reminded: 0 });
  expect(await outbox(), 'aucun nouvel e-mail').toHaveLength(5);
});

test('F9 une réservation expirée ne reçoit pas de rappel, une réservation annulée n\'expire pas', async ({ client, slots }) => {
  const api = await (await client()).api();
  const b = slots.block(30);
  const J = b.ms() - 12 * HOUR;
  await settleJobs(J);
  await setClock(b.ms() - 3 * DAY);
  const pending = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const cancelled = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15) });
  await api.mustCancel(cancelled.id);
  await clearOutbox();

  await setClock(J);
  expect(await runJobs()).toEqual({ expired: 1, reminded: 0 });
  expect((await outbox()).map((m) => [m.kind, m.booking_id])).toEqual([['booking_cancelled', pending.id]]);
  expect(await api.mustGet(cancelled.id), 'le motif d\'une annulation ne change pas').toMatchObject({ status: 'cancelled', cancel_reason: 'client' });
});

/* ---------- Les cas du jeu importé ---------- */

test('F9 jeu importé : les réservations pending trop anciennes ou commencées finissent expirées', async ({ admin, data }) => {
  const api = await (await admin()).api();
  // Assertion sur l'état final : ces deux lignes ont pu expirer lors d'une exécution précédente.
  await runJobs();
  for (const name of ['pending_old', 'pending_started']) {
    expect(await api.mustGet(data.case(name).id), `cas ${name}`).toMatchObject({ status: 'cancelled', cancel_reason: 'expired' });
  }
  // Les réservations confirmées du jeu, elles, ne bougent pas.
  for (const name of ['confirmed_soon', 'confirmed_reminded', 'confirmed_past', 'confirmed_far']) {
    expect((await api.mustGet(data.case(name).id)).status, `cas ${name}`).toBe('confirmed');
  }
});

test('F9 jeu importé : une réservation déjà rappelée dans le fichier ne l\'est pas de nouveau', async ({ data }) => {
  await clearOutbox();
  await runJobs();
  await runJobs();
  const reminded = data.case('confirmed_reminded').id;
  expect((await outbox()).filter((m) => m.kind === 'booking_reminder' && m.booking_id === reminded)).toEqual([]);
});
