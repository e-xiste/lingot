import { test, expect, realClock } from '../lib/fixtures';
import {
  allPages, bookingPage, clickNav, listRows, planning, scrapeRows, slotStarts, stats, tid, type ApiBooking,
} from '../lib/app';
import { byStartThenId } from '../lib/dataset';
import { at, day, iso, roundDiv } from '../lib/env';

test.afterAll(realClock);

/**
 * Groupe « volume » : à lancer seulement contre une application où le grand jeu (data/grand) a
 * été importé (./run.sh volume). Chaque page et chaque appel doit répondre juste, dans les délais
 * ordinaires de la suite : 15 secondes par page, 60 secondes par test sauf mention contraire.
 * Les attentes viennent des fichiers CSV, lus par la suite.
 */

const ids = (rows: { id: number }[]) => rows.map((r) => r.id);

test('V un client, un membre du personnel et un administrateur du grand jeu se connectent', async ({ imported, data }) => {
  expect(data.users, 'le grand jeu est celui que lit la suite (DATA_DIR)').toHaveLength(20042);
  await imported(data.clients[data.clients.length - 1].id);
  await imported(data.staff[data.staff.length - 1].id);
  await imported(data.admin.id);
});

test('V /staff/bookings : première page, suite par next-page, filtre par état', async ({ staff, data }) => {
  const s = await staff();
  const expected = byStartThenId(data.bookings);
  const first = await listRows(s.page, '/staff/bookings');
  expect(ids(first), 'les 50 premières réservations des fichiers').toEqual(ids(expected.slice(0, 50)));
  // Deux pages de plus, en suivant next-page.
  for (const page of [1, 2]) {
    await clickNav(s.page, tid(s.page, 'next-page'));
    expect(ids(await scrapeRows(s.page)), `page ${page + 1}`).toEqual(ids(expected.slice(page * 50, page * 50 + 50)));
  }
  // Les plus anciennes réservations annulées sont passées : elles ne changent pas pendant les tests.
  const cancelled = await listRows(s.page, '/staff/bookings', { status: 'cancelled' });
  expect(ids(cancelled)).toEqual(ids(expected.filter((b) => b.status === 'cancelled').slice(0, 50)));
});

test('V /staff/bookings : recherche par nom de prestation dans 200 000 réservations', async ({ staff, data }) => {
  const s = await staff();
  const service = data.services[10];
  const expected = byStartThenId(data.bookings.filter((b) => b.service_id === service.id && b.status === 'confirmed'));
  expect(expected.length).toBeGreaterThan(50);
  const rows = await listRows(s.page, '/staff/bookings', { q: service.name.toUpperCase(), status: 'confirmed' });
  expect(ids(rows)).toEqual(ids(expected.slice(0, 50)));
});

test('V /bookings d\'un client chargé : toutes ses pages, dans l\'ordre', async ({ imported, data }) => {
  test.setTimeout(180_000);
  const owner = data.cases.clients.heavy;
  const me = await imported(owner);
  const expected = byStartThenId(data.bookings.filter((b) => b.client_id === owner));
  const { pages } = await allPages(me.page, '/bookings');
  expect(pages.map((p) => p.length)).toEqual([50, 50, 50, 50, 50, 50]);
  expect(ids(pages.flat())).toEqual(ids(expected));
});

test('V API : pagination profonde des réservations du personnel, page et API d\'accord', async ({ staff, data }) => {
  test.setTimeout(300_000);
  const s = await staff();
  const api = await s.api();
  // Les réservations confirmées passées ne changent jamais : 30 pages de 100 lignes, suivies au curseur.
  const expected = byStartThenId(data.bookings.filter((b) => b.status === 'confirmed'));
  let cursor: string | null = null;
  const rows: ApiBooking[] = [];
  for (let page = 0; page < 30; page++) {
    const res = await api.bookings(cursor === null ? { status: 'confirmed', limit: 100 } : { status: 'confirmed', limit: 100, cursor });
    expect(res.status()).toBe(200);
    const json = (await res.json()) as { rows: ApiBooking[]; next_cursor: string | null };
    expect(json.rows).toHaveLength(100);
    expect(typeof json.next_cursor).toBe('string');
    rows.push(...json.rows);
    cursor = json.next_cursor;
  }
  expect(ids(rows)).toEqual(ids(expected.slice(0, 3000)));
  expect(rows[2999]).toEqual(data.asApi(expected[2999]));
  expect(ids(await listRows(s.page, '/staff/bookings', { status: 'confirmed' }))).toEqual(ids(expected.slice(0, 50)));
});

test('V API : une réservation au milieu du jeu, forme exacte', async ({ admin, data }) => {
  const a = await admin();
  const api = await a.api();
  for (const id of [1, 100_000, 200_000]) {
    const b = data.booking(id);
    if (b.status === 'pending') continue; // une réservation pending du jeu peut avoir expiré
    expect(await api.mustGet(id)).toEqual(data.asApi(b));
    expect(await bookingPage(a.page, id)).toMatchObject({ status: b.status, start: b.start, total: b.total_cents });
  }
});

test('V planning d\'un jour passé pour chaque membre du personnel', async ({ staff, data }) => {
  test.setTimeout(180_000);
  const s = await staff();
  const date = day(-100);
  for (const member of data.staff.slice(0, 10)) {
    const expected = byStartThenId(data.bookings.filter((b) => b.staff_id === member.id && b.start.slice(0, 10) === date && b.status !== 'cancelled'));
    const minutes = expected.reduce((n, b) => n + b.duration_min, 0);
    const view = await planning(s.page, date, member.id);
    expect(view.rows.map((r) => r.id), `staff ${member.id}`).toEqual(ids(expected));
    expect({ minutes: view.minutes, percent: view.percent }).toEqual({ minutes: String(minutes), percent: String(roundDiv(100 * minutes, 540)) });
  }
});

test('V chiffre d\'affaires : un mois, puis 366 jours', async ({ admin, data }) => {
  const a = await admin();
  for (const [from, to] of [[day(-40), day(-10)], [day(-367), day(-2)]]) {
    const expected = data.stats(from, to);
    expect(await stats(a.page, from, to), `du ${from} au ${to}`).toEqual({
      bookings: String(expected.bookings), revenue: expected.revenue, discounts: expected.discounts, average: expected.average,
    });
  }
});

test('V créneaux libres d\'un jour chargé, puis réservation : les nouveaux identifiants ne heurtent pas ceux du fichier', async ({ client, data }) => {
  const me = await client('volume');
  const api = await me.api();
  const service = data.catalog.find((s) => s.duration_min === 15) ?? data.catalog[0];
  const member = data.staff[0];
  // Un jour chargé du jeu, lu seulement : la page et l'API doivent s'accorder.
  const busy = day(20);
  const slotsApi = await api.mustSlots(service.id, busy, member.id);
  expect(await slotStarts(me.page, service.id, busy, member.id)).toEqual(slotsApi);
  expect(slotsApi.length, 'des créneaux sont pris ce jour-là').toBeLessThan((540 - service.duration_min) / 15 + 1);

  // Les jours +50 à +60 sont libres dans le grand jeu : le premier créneau encore libre y est pris.
  let booked: ApiBooking | null = null;
  for (let d = Number(data.cases.free_from_day); d <= 60 && booked === null; d++) {
    for (const start of await api.mustSlots(service.id, day(d), member.id)) {
      const res = await api.create({ service_id: service.id, staff_id: member.id, start });
      if (res.status() === 201) {
        booked = (await res.json()) as ApiBooking;
        break;
      }
    }
  }
  expect(booked, 'une réservation créée dans la zone libre').not.toBeNull();
  const created = booked as ApiBooking;
  expect(created.id).toBeGreaterThan(data.maxIds.booking);
  expect(created.client.id).toBeGreaterThan(data.maxIds.user);
  expect(Date.parse(created.start)).toBeGreaterThanOrEqual(at(Number(data.cases.free_from_day), '09:00'));
  expect(created.end).toBe(iso(Date.parse(created.start) + service.duration_min * 60_000));
  expect((await listRows(me.page, '/bookings')).map((r) => r.id)).toEqual([created.id]);
  await api.mustCancel(created.id);
});
