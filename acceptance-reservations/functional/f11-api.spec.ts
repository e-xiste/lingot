import { test, expect, realClock } from '../lib/fixtures';
import {
  Api, BOOKING_KEYS, createToken, expectApiDenied, expectApiError, expectBookingShape, isJson, open, tid,
  type ApiBooking, type ApiService,
} from '../lib/app';
import { CODE, SVC, byStartThenId } from '../lib/dataset';
import { DAY, day } from '../lib/env';
import { setClock } from '../lib/testapi';

test.afterAll(realClock);

const ids = (rows: { id: number }[]) => rows.map((r) => r.id);

/* ---------- Jetons ---------- */

test('F11 /settings : chaque clic crée un jeton, affiché une fois ; les précédents restent valables', async ({ client, request }) => {
  const me = await client();
  await open(me.page, '/settings');
  await expect(tid(me.page, 'token-value'), 'aucun jeton affiché avant le clic').toHaveCount(0);
  const first = await createToken(me.page);
  await open(me.page, '/settings');
  await expect(tid(me.page, 'token-value'), 'le jeton n\'est affiché qu\'une fois').toHaveCount(0);
  const second = await createToken(me.page);
  expect(second).not.toBe(first);
  for (const token of [first, second]) {
    const res = await new Api(request, token).bookings({ limit: 1 });
    expect(res.status()).toBe(200);
    expect(await res.json()).toEqual({ rows: [], next_cursor: null });
  }
});

test('F11 le jeton porte les droits du rôle de son propriétaire', async ({ staff }) => {
  // Un jeton de staff voit les réservations de tous.
  const all = await (await (await staff()).api()).bookings({ limit: 100 });
  const rows = ((await all.json()) as { rows: ApiBooking[] }).rows;
  expect(new Set(rows.map((r) => r.client.id)).size, 'plusieurs clients').toBeGreaterThan(1);
});

/* ---------- Prestations ---------- */

test('F11 GET /api/services : forme exacte, prestations actives, tri par nom puis identifiant', async ({ client, data }) => {
  const api = await (await client()).api();
  const res = await api.services({ limit: 100 });
  expect(res.status()).toBe(200);
  expect(isJson(res), 'Content-Type application/json').toBe(true);
  const json = (await res.json()) as { rows: ApiService[]; next_cursor: string | null };
  expect(Object.keys(json).sort()).toEqual(['next_cursor', 'rows']);
  for (const row of json.rows) expect(Object.keys(row).sort()).toEqual(['duration_min', 'id', 'name', 'price_cents']);
  const all = (await api.allServices({ limit: 100 })).flat();
  expect(all.filter((s) => s.id <= data.maxIds.service)).toEqual(
    data.catalog.map((s) => ({ id: s.id, name: s.name, duration_min: s.duration_min, price_cents: s.price_cents })),
  );
  expect(ids(all), 'la prestation inactive n\'y est pas').not.toContain(SVC.inactive);
});

test('F11 GET /api/services : limit et cursor', async ({ client, data }) => {
  const api = await (await client()).api();
  const whole = (await api.allServices({ limit: 100 })).flat();
  expect(whole.length, 'au moins les cinq prestations actives du jeu').toBeGreaterThanOrEqual(5);
  const pages = await api.allServices({ limit: 2 });
  expect(pages.every((p) => p.length <= 2), 'pages de 2 au plus').toBe(true);
  expect(pages.slice(0, -1).every((p) => p.length === 2), 'pages pleines sauf la dernière').toBe(true);
  expect(pages.flat(), 'même suite qu\'en une seule page').toEqual(whole);
  expect(ids(pages.flat().filter((s) => s.id <= data.maxIds.service))).toEqual(ids(data.catalog));
});

/* ---------- Forme d'une réservation ---------- */

test('F11 GET /api/bookings/{id} : forme exacte, valeurs des fichiers', async ({ admin, data }) => {
  const api = await (await admin()).api();
  for (const name of ['with_code', 'old_price', 'quoted_client', 'inactive_service', 'cancelled_client', 'cancelled_staff', 'cancelled_expired', 'confirmed_past']) {
    const b = data.case(name);
    const res = await api.booking(b.id);
    expect(res.status(), `cas ${name}`).toBe(200);
    expect(isJson(res), 'Content-Type application/json').toBe(true);
    expect(await res.json(), `cas ${name}`).toEqual(data.asApi(b));
  }
  // Les clés, dans la forme du sujet.
  expect(Object.keys(data.asApi(data.case('with_code'))).sort()).toEqual(BOOKING_KEYS);
});

test('F11 POST /api/bookings : 201 et la réservation, sans code, avec code, avec code nul', async ({ client, slots, data }) => {
  const me = await client();
  const api = await me.api();
  const b = slots.block(135);

  const res = await api.create({ service_id: SVC.vidange, staff_id: b.staffId, start: b.at() });
  expect(res.status()).toBe(201);
  expect(isJson(res), 'Content-Type application/json').toBe(true);
  const plain = (await res.json()) as ApiBooking;
  expectBookingShape(plain);
  expect(plain.id).toBeGreaterThan(data.maxIds.booking);
  expect(plain).toEqual({
    id: plain.id,
    status: 'pending',
    cancel_reason: null,
    service: { id: SVC.vidange, name: data.service(SVC.vidange).name },
    staff: { id: b.staffId, name: data.user(b.staffId).name },
    client: { id: plain.client.id, name: me.name },
    start: b.at(),
    end: b.at(45),
    duration_min: 45,
    price_cents: 1990,
    code: null,
    discount_percent: 0,
    discount_cents: 0,
    total_cents: 1990,
    attachment_count: 0,
  });
  expect(plain.client.id, 'identifiant du client hors de ceux du fichier').toBeGreaterThan(data.maxIds.user);

  const coded = await api.mustBook({ service_id: SVC.vidange, staff_id: b.staffId, start: b.at(45), code: CODE.valid });
  expect(coded).toMatchObject({ code: CODE.valid, discount_percent: 25, discount_cents: 498, total_cents: 1492, price_cents: 1990 });
  const nulled = await api.mustBook({ service_id: SVC.vidange, staff_id: b.staffId, start: b.at(90), code: null });
  expect(nulled).toMatchObject({ code: null, discount_percent: 0, discount_cents: 0, total_cents: 1990 });

  // La lecture rend la même chose que la création.
  expect(await api.mustGet(plain.id)).toEqual(plain);
  expect(await api.mustGet(coded.id)).toEqual(coded);
});

test('F11 confirmer et annuler : 200 et la réservation à jour', async ({ client, staff, slots }) => {
  const api = await (await client()).api();
  const s = await (await staff()).api();
  const b = slots.block(30);
  const mine = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const theirs = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15) });

  const res = await api.confirm(mine.id);
  expect(res.status()).toBe(200);
  expect(isJson(res)).toBe(true);
  expect(await res.json()).toEqual({ ...mine, status: 'confirmed' });
  expect(await api.mustCancel(mine.id)).toEqual({ ...mine, status: 'cancelled', cancel_reason: 'client' });

  expect(await s.mustConfirm(theirs.id)).toEqual({ ...theirs, status: 'confirmed' });
  expect(await s.mustCancel(theirs.id)).toEqual({ ...theirs, status: 'cancelled', cancel_reason: 'staff' });
  expect(await api.mustGet(theirs.id)).toEqual({ ...theirs, status: 'cancelled', cancel_reason: 'staff' });
});

/* ---------- Listes et pagination ---------- */

test('F11 GET /api/bookings d\'un client : les siennes, triées, 50 par défaut', async ({ imported, data }) => {
  const owner = data.cases.clients.two_pages;
  const api = await (await imported(owner)).api();
  const expected = byStartThenId(data.bookings.filter((b) => b.client_id === owner));

  const res = await api.bookings();
  expect(res.status()).toBe(200);
  expect(isJson(res)).toBe(true);
  const first = (await res.json()) as { rows: ApiBooking[]; next_cursor: string | null };
  expect(Object.keys(first).sort()).toEqual(['next_cursor', 'rows']);
  expect(first.rows, 'limit vaut 50 par défaut').toHaveLength(50);
  expect(typeof first.next_cursor, 'il reste des lignes : next_cursor est une chaîne').toBe('string');
  for (const row of first.rows) expectBookingShape(row);

  const pages = await api.allBookings();
  expect(pages.map((p) => p.length)).toEqual([50, 10]);
  const rows = pages.flat();
  expect(ids(rows)).toEqual(ids(expected));
  // Tout sauf l'état (une réservation pending du jeu a pu expirer) est celui des fichiers.
  const stable = (b: Record<string, unknown>) => ({ ...b, status: null, cancel_reason: null });
  expect(rows.map((r) => stable(r))).toEqual(expected.map((b) => stable(data.asApi(b))));
});

test('F11 pagination : limit de 1 à 100, cursor, next_cursor nul à la dernière page', async ({ imported, data }) => {
  const owner = data.cases.clients.two_pages;
  const api = await (await imported(owner)).api();
  const expected = ids(byStartThenId(data.bookings.filter((b) => b.client_id === owner)));

  for (const limit of [1, 7, 59, 100]) {
    const pages = await api.allBookings({ limit });
    expect(pages.slice(0, -1).every((p) => p.length === limit), `limit=${limit} : pages pleines`).toBe(true);
    expect(pages[pages.length - 1].length, `limit=${limit} : dernière page`).toBe(expected.length % limit || limit);
    expect(ids(pages.flat()), `limit=${limit} : ni doublon ni manque`).toEqual(expected);
  }
  const whole = (await (await api.bookings({ limit: 100 })).json()) as { rows: ApiBooking[]; next_cursor: string | null };
  expect(whole.rows).toHaveLength(60);
  expect(whole.next_cursor, 'tout tient dans la page : next_cursor nul').toBeNull();
  // Limite égale au nombre de lignes : les 60 lignes d'abord (une page vide ensuite est tolérée).
  expect(ids((await api.allBookings({ limit: 60 })).flat())).toEqual(expected);
});

test('F11 pagination : le filtre status suit le curseur', async ({ imported, data }) => {
  const owner = data.cases.clients.two_pages;
  const api = await (await imported(owner)).api();
  const confirmed = byStartThenId(data.bookings.filter((b) => b.client_id === owner && b.status === 'confirmed'));
  expect(confirmed.length).toBeGreaterThan(10);
  const pages = await api.allBookings({ status: 'confirmed', limit: 10 });
  expect(pages.length).toBeGreaterThan(1);
  expect(pages.flat().map((r) => data.asApi(data.booking(r.id))), 'lignes des fichiers').toEqual(pages.flat());
  expect(ids(pages.flat())).toEqual(ids(confirmed));
});

test('F11 GET /api/bookings pour le personnel : toutes les réservations, filtres status et q', async ({ staff, data }) => {
  test.setTimeout(180_000);
  const api = await (await staff()).api();
  const imported = (rows: ApiBooking[]) => rows.filter((r) => r.id <= data.maxIds.booking);

  const all = (await api.allBookings({ limit: 100 })).flat();
  expect(ids(all), 'début croissant puis identifiant').toEqual(ids(byStartThenId(all)));
  expect(ids(imported(all))).toEqual(ids(byStartThenId(data.bookings)));

  const confirmed = (await api.allBookings({ limit: 100, status: 'confirmed' })).flat();
  expect(confirmed.every((r) => r.status === 'confirmed')).toBe(true);
  expect(ids(imported(confirmed))).toEqual(ids(byStartThenId(data.bookings.filter((b) => b.status === 'confirmed'))));

  const owners = data.clients.filter((u) => /martin/i.test(u.name)).map((u) => u.id);
  const martin = byStartThenId(data.bookings.filter((b) => owners.includes(b.client_id)));
  expect(ids((await api.allBookings({ q: 'MARTIN' })).flat())).toEqual(ids(martin));
  expect(ids((await api.allBookings({ q: 'martin', status: 'confirmed', limit: 20 })).flat())).toEqual(
    ids(martin.filter((b) => b.status === 'confirmed')),
  );
  expect((await api.allBookings({ q: '' })).flat().length, 'un terme vide ne filtre rien').toBe(all.length);
});

test('F11 q pour un client : seulement parmi ses réservations', async ({ client, slots, data }) => {
  const me = await client();
  const api = await me.api();
  const b = slots.block(15);
  const mine = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  expect(ids((await api.allBookings({ q: data.service(SVC.diagnostic).name })).flat())).toEqual([mine.id]);
  expect(ids((await api.allBookings({ q: me.name.toUpperCase() })).flat())).toEqual([mine.id]);
  // Des réservations d'autres clients portent ces termes : il n'en voit aucune.
  expect((await api.allBookings({ q: data.service(SVC.vidange).name })).flat()).toEqual([]);
  expect((await api.allBookings({ q: 'martin' })).flat(), 'pas les « Martin » du jeu').toEqual([]);
});

/* ---------- Tableau des erreurs ---------- */

test('F11 jeton absent ou invalide : 401 unauthorized', async ({ anonymousApi, request, client, slots }) => {
  const me = await client();
  const mine = await me.api();
  const b = slots.block(15);
  const booking = await mine.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const cookies = new Api(me.request, null); // la session seule, sans jeton
  for (const [what, api] of [
    ['sans en-tête', anonymousApi],
    ['jeton inconnu', new Api(request, 'jeton-qui-n-existe-pas')],
    ['jeton tronqué', new Api(request, (mine.token as string).slice(0, -1))],
    ['cookie de session sans jeton', cookies],
  ] as const) {
    for (const res of [
      await api.services({ limit: 1 }),
      await api.slots(SVC.vidange, { date: b.date, staff_id: b.staffId }),
      await api.bookings({ limit: 1 }),
      await api.booking(booking.id),
      await api.create({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() }),
      await api.confirm(booking.id),
      await api.cancel(booking.id),
    ]) {
      expect(res.status(), `${what} : ${res.url()}`).toBe(401);
      expect(isJson(res), 'Content-Type application/json').toBe(true);
      await expectApiError(res, 401, 'unauthorized');
    }
  }
  expect((await mine.mustGet(booking.id)).status, 'rien n\'est modifié').toBe('pending');
});

test('F11 réservation inexistante : 403 forbidden ou 404 not_found', async ({ client, staff }) => {
  const missing = 2_000_000_000;
  for (const api of [await (await client()).api(), await (await staff()).api()]) {
    await expectApiDenied(await api.booking(missing));
    await expectApiDenied(await api.confirm(missing));
    await expectApiDenied(await api.cancel(missing));
  }
});

test('F11 prestation inexistante ou inactive dans l\'URL : 404 not_found', async ({ client, data }) => {
  const api = await (await client()).api();
  for (const id of [SVC.inactive, 2_000_000_000]) {
    const res = await api.slots(id, { date: day(20), staff_id: data.staff[0].id });
    expect(isJson(res)).toBe(true);
    await expectApiError(res, 404, 'not_found');
  }
});

test('F11 POST /api/bookings par un staff ou un admin : 403 forbidden', async ({ staff, admin, client, slots }) => {
  const b = slots.block(15);
  const body = { service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() };
  for (const actor of [await staff(), await admin()]) {
    await expectApiError(await (await actor.api()).create(body), 403, 'forbidden');
  }
  // Rien n'a été créé : le créneau est toujours libre pour un client.
  await (await (await client()).api()).mustBook(body);
});

test('F11 POST /api/bookings : champ manquant ou mal formé, 400 invalid', async ({ client, slots }) => {
  const me = await client();
  const api = await me.api();
  const b = slots.block(15);
  const good = { service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() };
  const bad: [string, unknown][] = [
    ['service_id manquant', { staff_id: good.staff_id, start: good.start }],
    ['staff_id manquant', { service_id: good.service_id, start: good.start }],
    ['start manquant', { service_id: good.service_id, staff_id: good.staff_id }],
    ['service_id qui n\'est pas un entier', { ...good, service_id: 'vidange' }],
    ['staff_id qui n\'est pas un entier', { ...good, staff_id: 'camille' }],
    ['start qui n\'est pas un instant', { ...good, start: 'demain matin' }],
    ['start réduit à une date', { ...good, start: b.date }],
    ['start numérique', { ...good, start: 1803891600 }],
    ['corps vide', {}],
    ['tableau', []],
  ];
  for (const [what, body] of bad) {
    const res = await api.create(body);
    expect(res.status(), what).toBe(400);
    expect(isJson(res), `${what} : Content-Type application/json`).toBe(true);
    await expectApiError(res, 400, 'invalid');
  }
  // Corps qui n'est pas du JSON.
  const res = await api.request.post('/api/bookings', {
    headers: { Authorization: `Bearer ${api.token}`, 'Content-Type': 'application/json' },
    data: '{"service_id": 2, "staff_id"',
    failOnStatusCode: false,
  });
  await expectApiError(res, 400, 'invalid');
  expect((await api.allBookings()).flat(), 'rien n\'est créé').toEqual([]);
  await api.mustBook(good);
});

test('F11 listes : limit hors bornes, status inconnu, q trop long, curseur mal formé, 400 invalid', async ({ client, staff }) => {
  const api = await (await client()).api();
  const s = await (await staff()).api();
  for (const limit of [0, 101, -1, 'dix', '2.5']) {
    await expectApiError(await api.bookings({ limit }), 400, 'invalid');
    await expectApiError(await api.services({ limit }), 400, 'invalid');
  }
  expect((await api.bookings({ limit: 1 })).status(), 'limit=1 admis').toBe(200);
  expect((await api.bookings({ limit: 100 })).status(), 'limit=100 admis').toBe(200);
  await expectApiError(await s.bookings({ status: 'done' }), 400, 'invalid');
  await expectApiError(await s.bookings({ q: 'k'.repeat(101) }), 400, 'invalid');
  expect((await s.bookings({ q: 'k'.repeat(100) })).status(), 'q de 100 caractères admis').toBe(200);
  await expectApiError(await s.bookings({ cursor: '!! pas un curseur !!' }), 400, 'invalid');
  await expectApiError(await s.services({ cursor: '!! pas un curseur !!' }), 400, 'invalid');
});

test('F11 code de remise non valable : 400 invalid_code', async ({ client, slots }) => {
  const api = await (await client()).api();
  const b = slots.block(15);
  const res = await api.create({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(), code: CODE.expired });
  expect(isJson(res)).toBe(true);
  await expectApiError(res, 400, 'invalid_code');
});

test('F11 créneau déjà occupé : 409 slot_taken', async ({ client, slots }) => {
  const api = await (await client()).api();
  const b = slots.block(15);
  const body = { service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() };
  await api.mustBook(body);
  const res = await api.create(body);
  expect(isJson(res)).toBe(true);
  await expectApiError(res, 409, 'slot_taken');
});

test('F11 confirmer ou annuler depuis un état qui ne le permet pas : 409 invalid_state', async ({ client, staff, slots }) => {
  const api = await (await client()).api();
  const s = await (await staff()).api();
  const b = slots.block(30);
  const confirmed = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const cancelled = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15) });
  await api.mustConfirm(confirmed.id);
  await api.mustCancel(cancelled.id);

  for (const actor of [api, s]) {
    await expectApiError(await actor.confirm(confirmed.id), 409, 'invalid_state');
    await expectApiError(await actor.confirm(cancelled.id), 409, 'invalid_state');
    await expectApiError(await actor.cancel(cancelled.id), 409, 'invalid_state');
  }
  expect(await api.mustGet(confirmed.id)).toMatchObject({ status: 'confirmed', cancel_reason: null });
  expect(await api.mustGet(cancelled.id), 'le motif d\'origine reste').toMatchObject({ status: 'cancelled', cancel_reason: 'client' });
});

test('F11 annulation trop tardive : 409 too_late', async ({ client, staff, slots }) => {
  const api = await (await client()).api();
  const s = await (await staff()).api();
  const b = slots.block(15);
  const booking = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  await api.mustConfirm(booking.id);

  await setClock(b.ms() - DAY + 60_000);
  const late = await api.cancel(booking.id);
  expect(isJson(late)).toBe(true);
  await expectApiError(late, 409, 'too_late');
  await setClock(b.ms() + 60_000);
  await expectApiError(await s.cancel(booking.id), 409, 'too_late');
  expect((await api.mustGet(booking.id)).status).toBe('confirmed');
});
