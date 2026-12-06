import { test, expect, realClock } from '../lib/fixtures';
import {
  allPages, createService, expectFormError, expectNoFormError, label, listRows, open, planning, planningPath,
  scrapePlanning, scrapeRows, scrapeStats, setField, stats, statsPath, submit, tid, type Row,
} from '../lib/app';
import { CODE, SVC, byStartThenId } from '../lib/dataset';
import { REF_MS, day, roundDiv, uid } from '../lib/env';

test.afterAll(realClock);

const ids = (rows: { id: number }[]) => rows.map((r) => r.id);
const sorted = (rows: Row[]) => byStartThenId(rows.map((r) => ({ ...r, start: r.start ?? '' })));

/* ---------- /staff/bookings ---------- */

test('F10 /staff/bookings : toutes les réservations, 50 lignes par page, triées par début puis identifiant', async ({ staff, data }) => {
  test.setTimeout(180_000);
  const s = await staff();
  await open(s.page, '/staff/bookings');
  await expect(tid(s.page, 'search-q')).toHaveCount(1);
  await expect(tid(s.page, 'search-submit')).toHaveCount(1);

  const { pages } = await allPages(s.page, '/staff/bookings');
  const rows = pages.flat();
  expect(pages.slice(0, -1).every((p) => p.length === 50), 'pages pleines de 50 lignes').toBe(true);
  expect(pages[pages.length - 1].length, 'dernière page : de 1 à 50 lignes').toBeGreaterThan(0);
  expect(pages[pages.length - 1].length).toBeLessThanOrEqual(50);
  expect(new Set(ids(rows)).size, 'aucun doublon').toBe(rows.length);
  expect(ids(rows), 'début croissant, puis identifiant').toEqual(ids(sorted(rows)));
  // Toutes les réservations du jeu y sont, de tous les clients et de tout le personnel.
  const imported = rows.filter((r) => r.id <= data.maxIds.booking);
  expect(ids(imported)).toEqual(ids(byStartThenId(data.bookings)));
});

test('F10 /staff/bookings : contenu d\'une ligne', async ({ admin, data }) => {
  const a = await admin();
  const b = data.case('with_code');
  // Le nom de famille de la cliente (sans accent) ne retient que ses quelques réservations : une seule page.
  const q = data.user(b.client_id).name.split(' ').pop() as string;
  expect(q).toMatch(/^[A-Za-z]+$/);
  const rows = await listRows(a.page, '/staff/bookings', { status: 'confirmed', q });
  const row = rows.find((r) => r.id === b.id);
  expect(row).toEqual({
    id: b.id,
    status: 'confirmed',
    start: b.start,
    client: data.user(b.client_id).name,
    service: data.service(b.service_id).name,
    staff: data.user(b.staff_id).name,
    total: b.total_cents,
    href: row?.href,
  });
  expect(new URL(row?.href ?? '', a.page.url()).pathname, 'booking-link').toBe(`/bookings/${b.id}`);
});

test('F10 filtre status : conservé par next-page, mêmes lignes que les fichiers', async ({ staff, data }) => {
  test.setTimeout(180_000);
  const s = await staff(1);
  // Les réservations confirmées du jeu ne changent jamais pendant les tests.
  const { pages, nextHrefs } = await allPages(s.page, '/staff/bookings', { status: 'confirmed' });
  const rows = pages.flat();
  expect(rows.every((r) => r.status === 'confirmed'), 'seulement des réservations confirmées').toBe(true);
  expect(nextHrefs.length, 'plus de 50 réservations confirmées : au moins deux pages').toBeGreaterThan(0);
  for (const href of nextHrefs) {
    const url = new URL(href);
    expect(url.pathname).toBe('/staff/bookings');
    expect(url.searchParams.get('status'), 'next-page conserve le filtre').toBe('confirmed');
    expect(url.searchParams.get('cursor'), 'next-page porte un curseur').toBeTruthy();
  }
  expect(ids(rows.filter((r) => r.id <= data.maxIds.booking))).toEqual(
    ids(byStartThenId(data.bookings.filter((b) => b.status === 'confirmed'))),
  );
  const cancelled = (await allPages(s.page, '/staff/bookings', { status: 'cancelled' })).pages.flat();
  expect(cancelled.every((r) => r.status === 'cancelled')).toBe(true);
  const pending = (await allPages(s.page, '/staff/bookings', { status: 'pending' })).pages.flat();
  expect(pending.every((r) => r.status === 'pending')).toBe(true);
});

test('F10 recherche par nom de client : sans tenir compte de la casse, conservée par next-page', async ({ staff, data }) => {
  const s = await staff();
  // « martin » : deux clients du jeu, 110 réservations, aucun autre nom de l'application.
  const owners = data.clients.filter((u) => /martin/i.test(u.name)).map((u) => u.id);
  const expected = ids(byStartThenId(data.bookings.filter((b) => owners.includes(b.client_id))));
  expect(expected).toHaveLength(110);

  for (const q of ['martin', 'MARTIN', 'mArTiN', 'arti']) {
    const { pages, nextHrefs } = await allPages(s.page, '/staff/bookings', { q });
    const rows = q === 'arti' ? pages.flat().filter((r) => r.id <= data.maxIds.booking && /martin/i.test(r.client)) : pages.flat();
    expect(ids(rows), `q=${q}`).toEqual(expected);
    if (q === 'arti') continue;
    expect(pages.map((p) => p.length), `q=${q} : pages`).toEqual([50, 50, 10]);
    for (const href of nextHrefs) expect(new URL(href).searchParams.get('q'), 'next-page conserve la recherche').toBe(q);
    expect(pages.flat().every((r) => /martin/i.test(r.client)), 'seulement ces clients').toBe(true);
  }
});

test('F10 recherche par nom de prestation', async ({ staff, data }) => {
  test.setTimeout(180_000);
  const s = await staff();
  const name = data.service(SVC.entretien).name;
  const { pages } = await allPages(s.page, '/staff/bookings', { q: name.toLowerCase() });
  const rows = pages.flat();
  expect(rows.every((r) => r.service.toLowerCase().includes(name.toLowerCase()) || r.client.toLowerCase().includes(name.toLowerCase())),
    'chaque ligne porte le terme dans le nom du client ou de la prestation').toBe(true);
  expect(ids(rows.filter((r) => r.id <= data.maxIds.booking))).toEqual(
    ids(byStartThenId(data.bookings.filter((b) => b.service_id === SVC.entretien))),
  );
});

test('F10 recherche et filtre status ensemble', async ({ staff, data }) => {
  const s = await staff();
  const owners = data.clients.filter((u) => /martin/i.test(u.name)).map((u) => u.id);
  const { pages, nextHrefs } = await allPages(s.page, '/staff/bookings', { q: 'Martin', status: 'confirmed' });
  expect(ids(pages.flat())).toEqual(
    ids(byStartThenId(data.bookings.filter((b) => owners.includes(b.client_id) && b.status === 'confirmed'))),
  );
  for (const href of nextHrefs) {
    expect(new URL(href).searchParams.get('q')).toBe('Martin');
    expect(new URL(href).searchParams.get('status')).toBe('confirmed');
  }
});

test('F10 recherche : %, _, * et \\ n\'ont aucun sens particulier', async ({ client, staff, slots }) => {
  const u = uid();
  const names = {
    percent: `x${u}%y`,
    underscore: `x${u}_y`,
    star: `x${u}*y`,
    backslash: `x${u}\\y`,
    plain: `x${u}zy`,
  };
  const b = slots.block(75);
  const booked: Record<string, number> = {};
  let minute = 0;
  for (const [key, name] of Object.entries(names)) {
    const api = await (await client('recherche', name)).api();
    booked[key] = (await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(minute) })).id;
    minute += 15;
  }
  const s = await staff();
  const found = async (q: string) => ids(await listRows(s.page, '/staff/bookings', { q })).sort((x, y) => x - y);
  const only = (...keys: string[]) => keys.map((k) => booked[k]).sort((x, y) => x - y);

  expect(await found(`x${u}`), 'le début commun retient les cinq').toEqual(only('percent', 'underscore', 'star', 'backslash', 'plain'));
  expect(await found(`x${u}%y`), '% littéral').toEqual(only('percent'));
  expect(await found(`x${u}_y`), '_ littéral').toEqual(only('underscore'));
  expect(await found(`x${u}*y`), '* littéral').toEqual(only('star'));
  expect(await found(`x${u}\\y`), '\\ littéral').toEqual(only('backslash'));
  expect(await found(`x${u}%`), '% en fin de terme').toEqual(only('percent'));
  expect(await found(`${u}_`), '_ en fin de terme').toEqual(only('underscore'));
  expect(await found(`${u}\\`), '\\ en fin de terme').toEqual(only('backslash'));
  expect(await found(`x${u}%zy`), '% ne remplace aucun caractère').toEqual([]);
  expect(await found(`X${u.toUpperCase()}ZY`), 'casse des lettres de a à z').toEqual(only('plain'));
});

test('F10 recherche par le formulaire : search-q et search-submit', async ({ client, staff, slots }) => {
  const name = `Formulaire ${uid()}`;
  const b = slots.block(15);
  const booking = await (await (await client('recherche', name)).api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const s = await staff();
  await open(s.page, '/staff/bookings');
  await setField(tid(s.page, 'search-q'), name.toUpperCase());
  await submit(s.page, tid(s.page, 'search-submit'));
  expect(new URL(s.page.url()).pathname).toBe('/staff/bookings');
  expect(ids(await scrapeRows(s.page))).toEqual([booking.id]);
});

test('F10 recherche : un terme vide ne filtre rien', async ({ staff }) => {
  const s = await staff();
  const all = ids(await listRows(s.page, '/staff/bookings'));
  expect(all).toHaveLength(50);
  expect(ids(await listRows(s.page, '/staff/bookings', { q: '' }))).toEqual(all);
  await expectNoFormError(s.page);
});

test('F10 recherche : 100 caractères admis, 101 refusés', async ({ staff }) => {
  const s = await staff();
  expect(await listRows(s.page, '/staff/bookings', { q: 'k'.repeat(100) }), 'aucun nom ne contient ce terme').toEqual([]);
  await expectNoFormError(s.page);
  await s.page.goto(`/staff/bookings?q=${'k'.repeat(101)}`);
  await expectFormError(s.page);
});

/* ---------- Planning ---------- */

test('F10 planning d\'un jour du jeu : lignes dans l\'ordre du temps, 300 minutes, 56 %', async ({ staff, data }) => {
  const s = await staff(2);
  const p = data.cases.planning as { staff_id: number; date: string; minutes: number; percent: number };
  const expected = byStartThenId(
    data.bookings.filter((b) => b.staff_id === p.staff_id && b.start.slice(0, 10) === p.date && b.status !== 'cancelled'),
  );
  const view = await planning(s.page, p.date, p.staff_id);
  expect(view.rows).toEqual(expected.map((b) => ({ id: b.id, start: b.start, end: b.end, status: b.status })));
  expect(view.rows.map((r) => r.id), 'la réservation annulée du jour n\'y est pas').not.toContain(data.case('planning_cancelled').id);
  expect({ minutes: view.minutes, percent: view.percent }).toEqual({ minutes: String(p.minutes), percent: String(p.percent) });
});

test('F10 taux d\'occupation : pending et confirmed comptent, cancelled non ; journée vide, journée pleine', async ({ client, staff, slots }) => {
  const api = await (await client()).api();
  const s = await staff();
  const d = slots.day();
  const occupancy = async () => {
    const view = await planning(s.page, d.date, d.staffId);
    return { ids: view.rows.map((r) => r.id), minutes: view.minutes, percent: view.percent };
  };
  const book = async (service: number, time: string) => (await api.mustBook({ service_id: service, staff_id: d.staffId, start: d.at(time) })).id;

  expect(await occupancy(), 'journée vide').toEqual({ ids: [], minutes: '0', percent: '0' });
  // Réservées dans le désordre : le planning les rend dans l'ordre du temps.
  const c = await book(SVC.conseil, '12:00'); // 30
  const a = await book(SVC.vidange, '09:00'); // 45
  const b = await book(SVC.diagnostic, '10:00'); // 15
  await api.mustConfirm(b);
  // 90 minutes : 16,67 → 17.
  expect(await occupancy()).toEqual({ ids: [a, b, c], minutes: '90', percent: '17' });
  // + 240 = 330 minutes : 61,11 → 61.
  const m = await book(SVC.montage, '13:00');
  expect(await occupancy()).toEqual({ ids: [a, b, c, m], minutes: '330', percent: '61' });
  // − 45 = 285 minutes : 52,78 → 53.
  await api.mustCancel(a);
  expect(await occupancy()).toEqual({ ids: [b, c, m], minutes: '285', percent: '53' });
  // 540 minutes : 100 %.
  await api.mustCancel(b);
  await api.mustCancel(c);
  const m0 = await book(SVC.montage, '09:00');
  const e = await book(SVC.entretien, '17:00');
  expect(await occupancy()).toEqual({ ids: [m0, m, e], minutes: '540', percent: '100' });

  const view = await planning(s.page, d.date, d.staffId);
  expect(view.rows).toEqual([
    { id: m0, start: d.at('09:00'), end: d.at('13:00'), status: 'pending' },
    { id: m, start: d.at('13:00'), end: d.at('17:00'), status: 'pending' },
    { id: e, start: d.at('17:00'), end: d.at('18:00'), status: 'pending' },
  ]);
});

test('F10 planning : chaque membre du personnel a le sien', async ({ client, admin, slots }) => {
  const api = await (await client()).api();
  const a = await admin();
  const d = slots.calendarDay();
  const [first, second] = d.staffIds;
  const booking = await api.mustBook({ service_id: SVC.entretien, staff_id: first, start: d.at('10:00') });
  expect((await planning(a.page, d.date, first)).rows.map((r) => r.id)).toEqual([booking.id]);
  expect(await planning(a.page, d.date, second)).toEqual({ rows: [], minutes: '0', percent: '0' });
});

test('F10 planning sans paramètre : aujourd\'hui, et le membre du personnel connecté', async ({ staff, data }) => {
  const s = await staff(1);
  const expected = byStartThenId(data.bookings.filter((b) => b.staff_id === s.id && b.start.slice(0, 10) === day(0) && b.status !== 'cancelled'));
  expect(expected.map((b) => b.id), 'le jeu lui donne un rendez-vous aujourd\'hui').toEqual([data.case('confirmed_reminded').id]);
  await open(s.page, planningPath());
  const view = await scrapePlanning(s.page);
  expect(view.rows).toEqual(expected.map((b) => ({ id: b.id, start: b.start, end: b.end, status: b.status })));
  const minutes = expected.reduce((n, b) => n + b.duration_min, 0);
  expect({ minutes: view.minutes, percent: view.percent }).toEqual({ minutes: String(minutes), percent: String(roundDiv(100 * minutes, 540)) });
});

test('F10 planning sans paramètre pour l\'administrateur : le staff de plus petit identifiant', async ({ admin, data }) => {
  const a = await admin();
  const first = data.staff[0];
  const expected = byStartThenId(data.bookings.filter((b) => b.staff_id === first.id && b.start.slice(0, 10) === day(0) && b.status !== 'cancelled'));
  expect(expected.map((b) => b.id)).toEqual([data.case('confirmed_soon').id]);
  await open(a.page, planningPath());
  expect((await scrapePlanning(a.page)).rows.map((r) => r.id)).toEqual(expected.map((b) => b.id));
});

/* ---------- Chiffre d'affaires ---------- */

test('F10 chiffre d\'affaires d\'une période passée du jeu : nombre, total, remises, panier moyen', async ({ admin, data }) => {
  const a = await admin();
  // Jusqu'à l'avant-veille de la date de référence : rien n'y change pendant les tests.
  for (const [from, to] of [[day(-60), day(-2)], [day(-30), day(-16)], [day(-15), day(-15)]]) {
    const expected = data.stats(from, to);
    expect(expected.bookings, `le jeu a des réservations confirmées du ${from} au ${to}`).toBeGreaterThan(0);
    expect(await stats(a.page, from, to), `du ${from} au ${to}`).toEqual({
      bookings: String(expected.bookings), revenue: expected.revenue, discounts: expected.discounts, average: expected.average,
    });
    await expectNoFormError(a.page);
  }
});

test('F10 chiffre d\'affaires : exemple du sujet, 1492 et 1001 donnent un panier moyen de 1247', async ({ admin, client, slots }) => {
  const a = await admin();
  const service = await createService(a.page, { name: label('Mille un'), duration: 15, price: 1001 });
  const api = await (await client()).api();
  const d = slots.calendarDay();
  const [s1, s2, s3] = d.staffIds;

  // Les deux bornes du jour comptent : 09:00 et le dernier créneau.
  const first = await api.mustBook({ service_id: SVC.vidange, staff_id: s1, start: d.at('09:00'), code: CODE.valid });
  const second = await api.mustBook({ service_id: service, staff_id: s2, start: d.at('17:45') });
  await api.mustConfirm(first.id);
  await api.mustConfirm(second.id);
  // Ni la réservation pending, ni l'annulée (même confirmée avant) ne comptent.
  await api.mustBook({ service_id: SVC.entretien, staff_id: s3, start: d.at('10:00') });
  const gone = await api.mustBook({ service_id: SVC.entretien, staff_id: s3, start: d.at('11:00') });
  await api.mustConfirm(gone.id);
  await api.mustCancel(gone.id);

  expect(await stats(a.page, d.date, d.date)).toEqual({ bookings: '2', revenue: 2493, discounts: 498, average: 1247 });
  await expect(tid(a.page, 'stats-revenue')).toHaveText('24,93 €');
  await expect(tid(a.page, 'stats-average')).toHaveText('12,47 €');
  // Une troisième réservation confirmée, gratuite : 2493 / 3 = 831.
  const free = await api.mustBook({ service_id: SVC.conseil, staff_id: s3, start: d.at('14:00') });
  await api.mustConfirm(free.id);
  expect(await stats(a.page, d.date, d.date)).toEqual({ bookings: '3', revenue: 2493, discounts: 498, average: 831 });
});

test('F10 chiffre d\'affaires d\'une période sans réservation : tout à zéro', async ({ admin }) => {
  const a = await admin();
  expect(await stats(a.page, day(-400), day(-390))).toEqual({ bookings: '0', revenue: 0, discounts: 0, average: 0 });
  await expect(tid(a.page, 'stats-average')).toHaveText('0,00 €');
});

test('F10 chiffre d\'affaires sans paramètre : aujourd\'hui', async ({ admin, data }) => {
  const a = await admin();
  // Aujourd'hui, le jeu ne porte que des réservations confirmées, qu'aucun test ne touche.
  const expected = data.stats(day(0), day(0));
  expect(expected.bookings).toBeGreaterThan(0);
  await open(a.page, statsPath());
  expect(await scrapeStats(a.page)).toEqual({
    bookings: String(expected.bookings), revenue: expected.revenue, discounts: expected.discounts, average: expected.average,
  });
});

test('F10 chiffre d\'affaires : une période de 366 jours est admise', async ({ admin, data }) => {
  const a = await admin();
  // Du jour −365 au jour 0 : 366 jours, dates incluses. Tout le passé du jeu y tient.
  const expected = data.stats(day(-365), day(0));
  expect(await stats(a.page, day(-365), day(0))).toMatchObject({ bookings: String(expected.bookings), revenue: expected.revenue });
  await expectNoFormError(a.page);
});

for (const [what, from, to] of [
  ['from postérieur à to', day(-10), day(-11)],
  ['plus de 366 jours', day(-400), day(0)],
  ['from mal formé', '01/02/2027', day(0)],
  ['to impossible', day(-10), '2027-02-30'],
] as const) {
  test(`F10 chiffre d'affaires, période invalide (${what}) : form-error`, async ({ admin }) => {
    const a = await admin();
    await a.page.goto(statsPath({ from, to }));
    await expectFormError(a.page);
  });
}

test('F10 l\'horloge de référence est bien celle des fichiers', async ({ data }) => {
  // Garde-fou de la suite : toutes les attentes « aujourd'hui » de ce fichier supposent cette date.
  expect(Date.parse(data.cases.ref)).toBe(REF_MS);
});
