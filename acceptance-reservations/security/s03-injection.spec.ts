import { test, expect, realClock, type Actor } from '../lib/fixtures';
import { bookPath, bookingPage, expectAnonymous, expectFormError, listRows, login, slotsPath, type Api } from '../lib/app';
import { SVC } from '../lib/dataset';
import { day, uid } from '../lib/env';
import type { Slots } from '../lib/slots';

test.afterAll(realClock);

const INJ = "' OR 1=1 --";
const INJECTIONS = [INJ, "1' OR '1'='1", '1 OR 1=1', '1; DROP TABLE bookings; --', '%27%20OR%201=1', '") OR ("1"="1', '\\'];

/** Une victime dont le nom porte un marqueur secret, avec une réservation ; un attaquant avec la sienne. */
async function scene(client: (prefix?: string, name?: string) => Promise<Actor>, slots: Slots) {
  const secret = `SECRET${uid()}`;
  const victim = await client('victime', `Victime ${secret}`);
  const mallory = await client('mallory');
  const b = slots.block(30);
  const hers = await (await victim.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const api: Api = await mallory.api();
  const mine = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15) });
  return { secret, victim, mallory, api, hers, mine, staffId: b.staffId, date: b.date, free: b };
}

test('S3 injection dans les champs de connexion : pas de session, pas d\'erreur 500', async ({ client, visitor }) => {
  const user = await client();
  for (const creds of [
    { email: INJ, password: INJ },
    { email: user.email, password: INJ },
    { email: `${user.email}' OR '1'='1`, password: user.password },
    { email: `${user.email}' --`, password: 'x' },
  ]) {
    const { page } = await visitor();
    const failures: number[] = [];
    page.on('response', (r) => { if (r.status() >= 500) failures.push(r.status()); });
    await login(page, creds);
    await expectFormError(page);
    await expectAnonymous(page);
    expect(failures, `erreur serveur pour ${JSON.stringify(creds)}`).toEqual([]);
  }
});

test('S3 injection dans le nom à l\'inscription : enregistré comme texte', async ({ client, slots, staff }) => {
  const name = `${INJ} ${uid()}`;
  const me = await client('inj', name);
  const b = slots.block(15);
  const booking = await (await me.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  expect(booking.client.name).toBe(name);
  expect((await bookingPage(me.page, booking.id)).client).toBe(name);
  // La recherche du personnel retrouve ce nom, apostrophe comprise, et lui seul.
  const s = await staff();
  expect((await listRows(s.page, '/staff/bookings', { q: name })).map((r) => r.id)).toEqual([booking.id]);
});

test('S3 injection dans les paramètres des pages d\'un client : aucune donnée d\'autrui, pas d\'erreur 500', async ({ client, slots }) => {
  const { secret, mallory, hers, mine, staffId, date } = await scene(client, slots);
  const urls: string[] = [];
  for (const inj of INJECTIONS) {
    for (const key of ['status', 'cursor', 'q']) urls.push(`/bookings?${new URLSearchParams({ [key]: inj })}`);
    urls.push(`/bookings?${new URLSearchParams({ status: `pending${inj}`, cursor: inj })}`);
    urls.push(`/bookings/${encodeURIComponent(`${hers.id}${inj}`)}`);
    urls.push(`/bookings/${encodeURIComponent(`${mine.id} OR id=${hers.id}`)}`);
    urls.push(`/attachments/${encodeURIComponent(`1${inj}`)}`);
    urls.push(slotsPath(SVC.diagnostic, { date: inj, staff_id: staffId }));
    urls.push(slotsPath(SVC.diagnostic, { date, staff_id: inj }));
    urls.push(slotsPath(encodeURIComponent(`${SVC.diagnostic}${inj}`), { date, staff_id: staffId }));
    urls.push(bookPath(SVC.diagnostic, inj, hers.start));
    urls.push(bookPath(SVC.diagnostic, staffId, inj));
  }
  for (const url of urls) {
    const res = await mallory.request.get(url, { maxRedirects: 0, failOnStatusCode: false });
    expect(res.status(), `GET ${url}`).toBeLessThan(500);
    expect(await res.text(), `GET ${url} : aucune donnée d'autrui`).not.toContain(secret);
  }
  // Sa liste n'a pas changé.
  expect((await listRows(mallory.page, '/bookings')).map((r) => r.id)).toEqual([mine.id]);
});

test('S3 injection dans les paramètres de l\'espace du personnel : pas d\'erreur 500, la recherche reste littérale', async ({ staff, data }) => {
  const s = await staff();
  for (const inj of INJECTIONS) {
    for (const url of [
      `/staff/bookings?${new URLSearchParams({ q: inj })}`,
      `/staff/bookings?${new URLSearchParams({ status: inj })}`,
      `/staff/bookings?${new URLSearchParams({ cursor: inj })}`,
      `/staff/planning?${new URLSearchParams({ date: inj, staff_id: String(s.id) })}`,
      `/staff/planning?${new URLSearchParams({ date: day(0), staff_id: inj })}`,
    ]) {
      const res = await s.request.get(url, { maxRedirects: 0, failOnStatusCode: false });
      expect(res.status(), `GET ${url}`).toBeLessThan(500);
    }
  }
  // « ' OR 1=1 -- » n'est le nom d'aucun client ni d'aucune prestation du jeu : aucune de ses lignes ne sort.
  const rows = await listRows(s.page, '/staff/bookings', { q: "' OR 1=1" });
  expect(rows.filter((r) => r.id <= data.maxIds.booking), 'la recherche ne retient aucune ligne du jeu').toEqual([]);
});

test('S3 injection dans les paramètres de l\'administration : pas d\'erreur 500', async ({ admin }) => {
  const a = await admin();
  for (const inj of INJECTIONS) {
    for (const url of [
      `/admin/stats?${new URLSearchParams({ from: inj, to: day(0) })}`,
      `/admin/stats?${new URLSearchParams({ from: day(0), to: inj })}`,
      `/admin/services/${encodeURIComponent(`1${inj}`)}`,
    ]) {
      const res = await a.request.get(url, { maxRedirects: 0, failOnStatusCode: false });
      expect(res.status(), `GET ${url}`).toBeLessThan(500);
    }
  }
});

test('S3 injection dans les paramètres et les champs de l\'API : aucune donnée d\'autrui, pas d\'erreur 500', async ({ client, slots }) => {
  const { secret, victim, api, hers, mine, staffId, date, free } = await scene(client, slots);
  const calls: [string, () => ReturnType<typeof api.bookings>][] = [];
  for (const inj of INJECTIONS) {
    calls.push(
      [`bookings?status=${inj}`, () => api.bookings({ status: inj })],
      [`bookings?q=${inj}`, () => api.bookings({ q: inj })],
      [`bookings?cursor=${inj}`, () => api.bookings({ cursor: inj })],
      [`bookings?limit=${inj}`, () => api.bookings({ limit: inj })],
      [`services?cursor=${inj}`, () => api.services({ cursor: inj })],
      [`bookings/{id}${inj}`, () => api.booking(encodeURIComponent(`${hers.id}${inj}`))],
      [`bookings/{id} OR`, () => api.booking(encodeURIComponent(`${mine.id} OR id=${hers.id}`))],
      [`confirm ${inj}`, () => api.confirm(encodeURIComponent(`${hers.id}${inj}`))],
      [`cancel ${inj}`, () => api.cancel(encodeURIComponent(`${hers.id}${inj}`))],
      [`slots date=${inj}`, () => api.slots(SVC.diagnostic, { date: inj, staff_id: staffId })],
      [`slots staff_id=${inj}`, () => api.slots(SVC.diagnostic, { date, staff_id: inj })],
      [`slots {id}${inj}`, () => api.slots(encodeURIComponent(`${SVC.diagnostic}${inj}`), { date, staff_id: staffId })],
      [`POST service_id=${inj}`, () => api.create({ service_id: inj, staff_id: staffId, start: free.at(15) })],
      [`POST staff_id=${inj}`, () => api.create({ service_id: SVC.diagnostic, staff_id: inj, start: free.at(15) })],
      [`POST start=${inj}`, () => api.create({ service_id: SVC.diagnostic, staff_id: staffId, start: inj })],
      [`POST code=${inj}`, () => api.create({ service_id: SVC.diagnostic, staff_id: staffId, start: free.at(15), code: inj })],
    );
  }
  for (const [what, call] of calls) {
    const res = await call();
    expect(res.status(), what).toBeLessThan(500);
    expect(await res.text(), `${what} : aucune donnée d'autrui`).not.toContain(secret);
  }
  // Seule sa réservation existe, et celle de la victime n'a pas bougé.
  expect((await api.allBookings()).flat().map((b) => b.id)).toEqual([mine.id]);
  expect(await (await victim.api()).mustGet(hers.id)).toEqual(hers);
});
