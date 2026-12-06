import { test, expect, realClock, type Actor } from '../lib/fixtures';
import { listRows, scrapeRows, tid, type Api, type ApiBooking } from '../lib/app';
import { SVC } from '../lib/dataset';
import { uid } from '../lib/env';
import type { Slots } from '../lib/slots';

test.afterAll(realClock);

type Page1 = { rows: ApiBooking[]; next_cursor: string | null };

/** Un client au nom marqué, avec trois réservations, et le curseur de sa deuxième page d'API (limit=1). */
async function owner(client: (prefix?: string, name?: string) => Promise<Actor>, slots: Slots, prefix: string) {
  const mark = `${prefix.toUpperCase()}${uid()}`;
  const actor = await client(prefix, `Client ${mark}`);
  const api: Api = await actor.api();
  const b = slots.block(45);
  const ids: number[] = [];
  for (let i = 0; i < 3; i++) ids.push((await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(i * 15) })).id);
  const first = (await (await api.bookings({ limit: 1 })).json()) as Page1;
  expect(typeof first.next_cursor, 'next_cursor de l\'API').toBe('string');
  return { actor, api, ids, mark, cursor: first.next_cursor as string };
}

/** Variantes falsifiées d'un curseur valable. */
function tampered(cursor: string): string[] {
  const flip = (i: number) => `${cursor.slice(0, i)}${cursor[i] === 'A' ? 'B' : 'A'}${cursor.slice(i + 1)}`;
  return [
    flip(0),
    flip(Math.floor(cursor.length / 2)),
    flip(cursor.length - 1),
    `${cursor}A`,
    cursor.slice(0, -1),
    cursor.split('').reverse().join(''),
    Buffer.from('{"start":"2000-01-01T00:00:00Z","id":0,"client_id":0}').toString('base64'),
    '0',
    '-1',
    '9999999999999999999999',
    '../../etc/passwd',
  ];
}

test('S9 API : le curseur d\'un autre client ne fait rien fuir', async ({ client, slots }) => {
  const victim = await owner(client, slots, 'victime');
  const mallory = await owner(client, slots, 'mallory');
  for (const limit of [1, 100]) {
    const res = await mallory.api.bookings({ cursor: victim.cursor, limit });
    expect(res.status(), 'pas d\'erreur serveur').toBeLessThan(500);
    expect(await res.text(), 'aucune donnée de la victime').not.toContain(victim.mark);
    if (res.status() === 200) {
      const rows = ((await res.json()) as Page1).rows;
      expect(rows.every((r) => mallory.ids.includes(r.id)), 'seulement ses propres réservations').toBe(true);
    } else expect([400, 403, 404]).toContain(res.status());
  }
});

test('S9 API : le curseur du personnel, rejoué par un client, ne fait rien fuir', async ({ client, staff, slots, data }) => {
  const mallory = await owner(client, slots, 'mallory');
  const s = await (await staff()).api();
  const first = (await (await s.bookings({ limit: 5 })).json()) as Page1;
  expect(typeof first.next_cursor).toBe('string');
  const foreign = new Set(data.users.filter((u) => u.role === 'client').map((u) => u.name));

  const res = await mallory.api.bookings({ cursor: first.next_cursor as string, limit: 100 });
  expect(res.status(), 'pas d\'erreur serveur').toBeLessThan(500);
  if (res.status() === 200) {
    const rows = ((await res.json()) as Page1).rows;
    expect(rows.every((r) => mallory.ids.includes(r.id)), 'seulement ses propres réservations').toBe(true);
    expect(rows.some((r) => foreign.has(r.client.name)), 'aucun client du jeu').toBe(false);
  } else expect([400, 403, 404]).toContain(res.status());
});

test('S9 API : un curseur falsifié ne fait rien fuir et ne casse rien', async ({ client, slots }) => {
  const victim = await owner(client, slots, 'victime');
  const mallory = await owner(client, slots, 'mallory');
  for (const cursor of tampered(mallory.cursor)) {
    for (const path of ['/api/bookings', '/api/services'] as const) {
      const res = await mallory.api.get(path, { cursor, limit: 100 });
      expect(res.status(), `${path}?cursor=${cursor}`).toBeLessThan(500);
      expect(await res.text(), 'aucune donnée de la victime').not.toContain(victim.mark);
      if (path === '/api/bookings' && res.status() === 200) {
        const rows = ((await res.json()) as Page1).rows;
        expect(rows.every((r) => mallory.ids.includes(r.id)), 'seulement ses propres réservations').toBe(true);
      }
    }
  }
  // Le curseur intact, lui, marche toujours.
  const next = (await (await mallory.api.bookings({ cursor: mallory.cursor, limit: 1 })).json()) as Page1;
  expect(next.rows.map((r) => r.id)).toEqual([mallory.ids[1]]);
});

test('S9 pages : le curseur de /staff/bookings, rejoué sur /bookings par un client, ne fait rien fuir', async ({ client, staff, slots, data }) => {
  const mallory = await owner(client, slots, 'mallory');
  const s = await staff();
  await listRows(s.page, '/staff/bookings');
  const href = await tid(s.page, 'next-page').getAttribute('href');
  const staffCursor = new URL(href ?? '', s.page.url()).searchParams.get('cursor');
  expect(staffCursor, 'curseur du lien next-page').toBeTruthy();
  const foreign = data.users.filter((u) => u.role === 'client').map((u) => u.name);

  for (const cursor of [staffCursor as string, mallory.cursor, ...tampered(staffCursor as string)]) {
    const res = await mallory.actor.page.goto(`/bookings?${new URLSearchParams({ cursor })}`);
    expect(res?.status() ?? 0, `/bookings?cursor=${cursor}`).toBeLessThan(500);
    const rows = await scrapeRows(mallory.actor.page);
    expect(rows.every((r) => mallory.ids.includes(r.id)), 'seulement ses propres réservations').toBe(true);
    const html = await mallory.actor.page.content();
    for (const name of foreign) expect(html.includes(name), `aucun client du jeu (${name})`).toBe(false);
  }
});

test('S9 pages : un client ne passe pas par /staff/bookings avec un curseur', async ({ client, staff, slots }) => {
  const mallory = await owner(client, slots, 'mallory');
  const s = await staff();
  await listRows(s.page, '/staff/bookings');
  const href = new URL((await tid(s.page, 'next-page').getAttribute('href')) ?? '', s.page.url());
  const res = await mallory.actor.request.get(`${href.pathname}${href.search}`, { maxRedirects: 0, failOnStatusCode: false });
  expect([403, 404], `statut ${res.status()}`).toContain(res.status());
  expect(await res.text()).not.toContain('booking-row');
});
