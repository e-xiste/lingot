import { test, expect, realClock } from '../lib/fixtures';
import {
  allPages, bookByPage, bookPath, bookingPage, cancelByPage, codeName, codeRow, confirmByPage, createCode,
  createService, expectApiError, expectFormError, label, listRows, open, readMoney, scrapeBooking, submitBooking, tid, type Api,
} from '../lib/app';
import { CODE, SVC, byStartThenId } from '../lib/dataset';
import { DAY, HOUR, at, day, iso } from '../lib/env';
import { setClock } from '../lib/testapi';

test.afterAll(realClock);

/* ---------- Réserver par les pages ---------- */

test('F6 page de réservation : prestation, membre du personnel, début, prix, champ de code', async ({ client, slots, data }) => {
  const me = await client();
  const b = slots.block(45);
  await open(me.page, bookPath(SVC.vidange, b.staffId, b.at()));
  await expect(tid(me.page, 'book-service')).toHaveText(data.service(SVC.vidange).name);
  await expect(tid(me.page, 'book-staff')).toHaveText(data.user(b.staffId).name);
  await expect(tid(me.page, 'book-start')).toHaveAttribute('data-start', b.at());
  expect(await readMoney(me.page, 'book-price')).toBe(1990);
  await expect(tid(me.page, 'book-code')).toHaveCount(1);
  await expect(tid(me.page, 'book-submit')).toHaveCount(1);
});

test('F6 réserver sans code : redirection vers la réservation, état pending, montants', async ({ client, slots, data }) => {
  const me = await client();
  const b = slots.block(45);
  const id = await bookByPage(me.page, SVC.vidange, b.staffId, b.at());
  expect(id, 'identifiant hors de ceux du fichier').toBeGreaterThan(data.maxIds.booking);
  expect(await scrapeBooking(me.page)).toEqual({
    status: 'pending',
    cancelReason: null,
    service: data.service(SVC.vidange).name,
    staff: data.user(b.staffId).name,
    client: me.name,
    start: b.at(),
    end: b.at(45),
    price: 1990,
    discount: 0,
    total: 1990,
    code: '',
    canConfirm: true,
    canCancel: true,
    attachments: [],
    canUpload: true,
  });
  const rows = await listRows(me.page, '/bookings');
  expect(rows).toEqual([
    {
      id,
      status: 'pending',
      start: b.at(),
      client: me.name,
      service: data.service(SVC.vidange).name,
      staff: data.user(b.staffId).name,
      total: 1990,
      href: rows[0]?.href,
    },
  ]);
  expect(new URL(rows[0].href ?? '', me.page.url()).pathname, 'booking-link').toBe(`/bookings/${id}`);
});

test('F6 code saisi avec espaces et minuscules : 1990 à 25 % donne 498 de remise et 1492 de total', async ({ client, slots }) => {
  const me = await client();
  const b = slots.block(45);
  await bookByPage(me.page, SVC.vidange, b.staffId, b.at(), `  ${CODE.valid.toLowerCase()} `);
  const view = await scrapeBooking(me.page);
  expect(view).toMatchObject({ code: CODE.valid, price: 1990, discount: 498, total: 1492 });
  await expect(tid(me.page, 'booking-total')).toHaveText('14,92 €');
  await expect(tid(me.page, 'booking-discount')).toHaveText('4,98 €');
});

test('F6 l\'API met aussi le code en majuscules, sans ses espaces', async ({ client, slots }) => {
  const api = await (await client()).api();
  const b = slots.block(45);
  const booking = await api.mustBook({ service_id: SVC.vidange, staff_id: b.staffId, start: b.at(), code: ` ${CODE.valid.toLowerCase()}  ` });
  expect(booking).toMatchObject({ code: CODE.valid, discount_percent: 25, discount_cents: 498, total_cents: 1492 });
});

/* ---------- Arrondi ---------- */

test('F6 arrondi : les deux exemples du sujet', async ({ admin, client, slots }) => {
  const a = await admin();
  const fifteen = codeName('Q');
  await createCode(a.page, { code: fifteen, percent: 15 });
  const api = await (await client()).api();
  const b = slots.block(60);
  // 1990 × 25 % = 497,5 : le demi monte.
  expect(await api.mustBook({ service_id: SVC.vidange, staff_id: b.staffId, start: b.at(), code: CODE.valid })).toMatchObject({
    price_cents: 1990, discount_percent: 25, discount_cents: 498, total_cents: 1492,
  });
  // 1999 × 15 % = 299,85.
  expect(await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(45), code: fifteen })).toMatchObject({
    price_cents: 1999, discount_percent: 15, discount_cents: 300, total_cents: 1699,
  });
});

test('F6 arrondi : demi exact, juste en dessous, juste au-dessus', async ({ admin, client, slots }) => {
  const a = await admin();
  const half = codeName('H');
  const third = codeName('T');
  await createCode(a.page, { code: half, percent: 50 });
  await createCode(a.page, { code: third, percent: 33 });
  const stem = label('Arrondi');
  const cents = async (price: number) => createService(a.page, { name: `${stem} ${price}`, duration: 15, price });
  const one = await cents(1);
  const three = await cents(3);
  const fifty = await cents(50);
  const api = await (await client()).api();
  const b = slots.block(75);
  const book = (service_id: number, code: string, minute: number) =>
    api.mustBook({ service_id, staff_id: b.staffId, start: b.at(minute), code });

  // 1 × 50 % = 0,5 → 1 ; 3 × 50 % = 1,5 → 2.
  expect(await book(one, half, 0)).toMatchObject({ discount_cents: 1, total_cents: 0 });
  expect(await book(three, half, 15)).toMatchObject({ discount_cents: 2, total_cents: 1 });
  // 1 × 33 % = 0,33 → 0 ; 3 × 33 % = 0,99 → 1 ; 50 × 33 % = 16,5 → 17.
  expect(await book(one, third, 30)).toMatchObject({ discount_cents: 0, total_cents: 1 });
  expect(await book(three, third, 45)).toMatchObject({ discount_cents: 1, total_cents: 2 });
  expect(await book(fifty, third, 60)).toMatchObject({ discount_cents: 17, total_cents: 33 });
});

test('F6 arrondi : remise de 100 %, prix nul, prix maximal', async ({ admin, client, slots }) => {
  const a = await admin();
  const full = codeName('C');
  const one = codeName('U');
  await createCode(a.page, { code: full, percent: 100 });
  await createCode(a.page, { code: one, percent: 1 });
  const me = await client();
  const api = await me.api();
  const d = slots.day();

  const free = await api.mustBook({ service_id: SVC.vidange, staff_id: d.staffId, start: d.at('09:00'), code: full });
  expect(free, '100 %').toMatchObject({ price_cents: 1990, discount_percent: 100, discount_cents: 1990, total_cents: 0 });
  const zero = await api.mustBook({ service_id: SVC.conseil, staff_id: d.staffId, start: d.at('10:00'), code: CODE.valid });
  expect(zero, 'prix nul').toMatchObject({ price_cents: 0, discount_percent: 25, discount_cents: 0, total_cents: 0 });
  const big = await api.mustBook({ service_id: SVC.montage, staff_id: d.staffId, start: d.at('11:00'), code: one });
  expect(big, '1 000 000 à 1 %').toMatchObject({ price_cents: 1000000, discount_cents: 10000, total_cents: 990000 });

  // Les mêmes montants sur les pages, au format du sujet.
  await open(me.page, `/bookings/${free.id}`);
  await expect(tid(me.page, 'booking-total')).toHaveText('0,00 €');
  await expect(tid(me.page, 'booking-discount')).toHaveText('19,90 €');
  await open(me.page, `/bookings/${big.id}`);
  await expect(tid(me.page, 'booking-price')).toHaveText('10000,00 €');
  await expect(tid(me.page, 'booking-discount')).toHaveText('100,00 €');
  await expect(tid(me.page, 'booking-total')).toHaveText('9900,00 €');
});

/* ---------- Codes non valables ---------- */

for (const [what, code] of [
  ['inconnu', 'INCONNU404'],
  ['inactif', CODE.inactive],
  ['expiré', CODE.expired],
  ['épuisé', CODE.exhausted],
] as const) {
  test(`F6 code ${what} : form-error par la page, 400 invalid_code par l'API, rien n'est créé`, async ({ client, slots }) => {
    const me = await client();
    const api = await me.api();
    const b = slots.block(45);
    await submitBooking(me.page, SVC.vidange, b.staffId, b.at(), code);
    await expectFormError(me.page);
    await expectApiError(await api.create({ service_id: SVC.vidange, staff_id: b.staffId, start: b.at(), code }), 400, 'invalid_code');
    expect(await listRows(me.page, '/bookings'), 'aucune réservation').toEqual([]);
    // Le créneau est resté libre.
    await api.mustBook({ service_id: SVC.vidange, staff_id: b.staffId, start: b.at() });
  });
}

test('F6 date limite d\'un code : valable ce jour-là, plus le lendemain', async ({ admin, client, slots }) => {
  const a = await admin();
  const code = codeName('D');
  await createCode(a.page, { code, percent: 10, validUntil: day(0) });
  const api = await (await client()).api();
  const b = slots.block(30);

  await setClock(at(0, '23:59:59'));
  expect((await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(), code })).code).toBe(code);
  await setClock(at(1, '00:00:00'));
  await expectApiError(await api.create({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15), code }), 400, 'invalid_code');
});

test('F6 nombre maximal d\'utilisations : une réservation annulée compte toujours', async ({ admin, client, slots }) => {
  const a = await admin();
  const code = codeName('M');
  await createCode(a.page, { code, percent: 10, maxUses: 2 });
  const api = await (await client()).api();
  const b = slots.block(45);
  const body = (minute: number) => ({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(minute), code });

  const first = await api.mustBook(body(0));
  await api.mustCancel(first.id);
  await api.mustBook(body(15));
  await expectApiError(await api.create(body(30)), 400, 'invalid_code');
  expect(await codeRow(a.page, code)).toMatchObject({ uses: '2', maxUses: '2' });
});

/* ---------- Créneau pris ---------- */

test('F6 créneau déjà occupé : form-error par la page, 409 slot_taken par l\'API, rien n\'est créé', async ({ client, slots }) => {
  const first = await client('premier');
  const second = await client('second');
  const api = await second.api();
  const b = slots.block(120);
  await (await first.api()).mustBook({ service_id: SVC.entretien, staff_id: b.staffId, start: b.at(30) }); // [30, 90[

  await submitBooking(second.page, SVC.entretien, b.staffId, b.at(30));
  await expectFormError(second.page);
  for (const [what, service, minute] of [
    ['même intervalle', SVC.entretien, 30],
    ['déborde sur le début', SVC.vidange, 0], // [0, 45[
    ['déborde sur la fin', SVC.vidange, 75], // [75, 120[
    ['contenu', SVC.diagnostic, 45], // [45, 60[
  ] as const) {
    const res = await api.create({ service_id: service, staff_id: b.staffId, start: b.at(minute) });
    expect(res.status(), what).toBe(409);
    await expectApiError(res, 409, 'slot_taken');
  }
  expect(await listRows(second.page, '/bookings'), 'aucune réservation').toEqual([]);
});

test('F6 deux intervalles qui se touchent ne se chevauchent pas', async ({ client, slots }) => {
  const api = await (await client()).api();
  const b = slots.block(105);
  await api.mustBook({ service_id: SVC.vidange, staff_id: b.staffId, start: b.at(30) }); // [30, 75[
  // Finit là où l'autre commence, puis commence là où l'autre finit.
  await api.mustBook({ service_id: SVC.conseil, staff_id: b.staffId, start: b.at(0) }); // [0, 30[
  await api.mustBook({ service_id: SVC.conseil, staff_id: b.staffId, start: b.at(75) }); // [75, 105[
});

test('F6 le même intervalle reste libre chez un autre membre du personnel', async ({ client, slots }) => {
  const api = await (await client()).api();
  const d = slots.calendarDay();
  for (const staffId of d.staffIds) {
    await api.mustBook({ service_id: SVC.entretien, staff_id: staffId, start: d.at('10:00') });
  }
});

test('F6 une réservation annulée libère son créneau', async ({ client, slots }) => {
  const first = await client('premier');
  const second = await client('second');
  const b = slots.block(60);
  const body = { service_id: SVC.entretien, staff_id: b.staffId, start: b.at() };
  const booking = await (await first.api()).mustBook(body);
  await expectApiError(await (await second.api()).create(body), 409, 'slot_taken');
  await (await first.api()).mustCancel(booking.id);
  await bookByPage(second.page, SVC.entretien, b.staffId, b.at());
});

/* ---------- Conditions 1 à 4 d'un créneau libre ---------- */

test('F6 début hors d\'un quart d\'heure : 400 invalid', async ({ client, slots }) => {
  const api = await (await client()).api();
  const d = slots.day();
  for (const time of ['10:07:00', '10:00:30', '10:14:59', '10:15:01']) {
    await expectApiError(await api.create({ service_id: SVC.diagnostic, staff_id: d.staffId, start: d.at(time) }), 400, 'invalid');
  }
  expect(await api.mustSlots(SVC.diagnostic, d.date, d.staffId), 'rien n\'est créé').toHaveLength(36);
});

test('F6 hors des horaires d\'ouverture : 400 invalid ; 09:00 et une fin à 18:00 sont admis', async ({ client, slots }) => {
  const api = await (await client()).api();
  const d = slots.day();
  const refused: [string, number, string][] = [
    ['début à 08:45', SVC.diagnostic, '08:45'],
    ['début à 00:00', SVC.diagnostic, '00:00'],
    ['fin à 18:15', SVC.vidange, '17:30'],
    ['début à 18:00', SVC.diagnostic, '18:00'],
    ['240 minutes à partir de 14:15', SVC.montage, '14:15'],
    ['début à 23:45, fin le lendemain', SVC.conseil, '23:45'],
  ];
  for (const [what, service, time] of refused) {
    const res = await api.create({ service_id: service, staff_id: d.staffId, start: d.at(time) });
    expect(res.status(), what).toBe(400);
    await expectApiError(res, 400, 'invalid');
  }
  expect((await api.mustBook({ service_id: SVC.diagnostic, staff_id: d.staffId, start: d.at('09:00') })).end).toBe(d.at('09:15'));
  expect((await api.mustBook({ service_id: SVC.vidange, staff_id: d.staffId, start: d.at('17:15') })).end).toBe(d.at('18:00'));
  expect((await api.mustBook({ service_id: SVC.montage, staff_id: d.staffId, start: d.at('09:15') })).end).toBe(d.at('13:15'));
});

test('F6 début passé ou égal à maintenant : 400 invalid ; une seconde plus tard suffit', async ({ client, slots }) => {
  const api = await (await client()).api();
  const d = slots.day();
  const body = (time: string) => ({ service_id: SVC.diagnostic, staff_id: d.staffId, start: d.at(time) });

  await setClock(d.ms('12:00'));
  await expectApiError(await api.create(body('11:45')), 400, 'invalid');
  await expectApiError(await api.create(body('12:00')), 400, 'invalid');
  await setClock(d.ms('12:14:59'));
  expect((await api.mustBook(body('12:15'))).status).toBe('pending');
});

test('F6 début à une date passée : 400 invalid', async ({ client, data }) => {
  const api = await (await client()).api();
  // Bien avant la première réservation du jeu : le créneau n'est occupé par personne.
  await expectApiError(
    await api.create({ service_id: SVC.diagnostic, staff_id: data.staff[2].id, start: iso(at(-200, '12:00')) }),
    400,
    'invalid',
  );
});

test('F6 fenêtre de 60 jours : le jour +60 est admis, le jour +61 refusé', async ({ client, data }) => {
  const api = await (await client()).api();
  const staffId = data.staff[0].id;
  await expectApiError(await api.create({ service_id: SVC.diagnostic, staff_id: staffId, start: iso(at(61, '09:00')) }), 400, 'invalid');
  // Dernière heure du dernier jour : seule la date compte.
  const booking = await api.mustBook({ service_id: SVC.diagnostic, staff_id: staffId, start: iso(at(60, '17:45')) });
  expect(booking.start).toBe(iso(at(60, '17:45')));
});

test('F6 on ne réserve ni une prestation inactive ou inconnue, ni auprès d\'un administrateur ou d\'un client', async ({ client, slots, data }) => {
  const me = await client();
  const api = await me.api();
  const b = slots.block(30);
  const bad: [string, object][] = [
    ['prestation inactive', { service_id: SVC.inactive, staff_id: b.staffId, start: b.at() }],
    ['prestation inconnue', { service_id: 2_000_000_000, staff_id: b.staffId, start: b.at() }],
    ['auprès de l\'administrateur', { service_id: SVC.conseil, staff_id: data.admin.id, start: b.at() }],
    ['auprès d\'un client', { service_id: SVC.conseil, staff_id: data.clients[0].id, start: b.at() }],
    ['auprès d\'un inconnu', { service_id: SVC.conseil, staff_id: 2_000_000_000, start: b.at() }],
  ];
  for (const [what, body] of bad) {
    const res = await api.create(body);
    expect(res.status(), what).toBe(400);
    await expectApiError(res, 400, 'invalid');
  }
  expect(await listRows(me.page, '/bookings'), 'aucune réservation').toEqual([]);
});

/* ---------- Vie d'une réservation, par les pages ---------- */

test('F6 le client confirme puis annule sa réservation', async ({ client, slots }) => {
  const me = await client();
  const b = slots.block(45);
  const id = await bookByPage(me.page, SVC.vidange, b.staffId, b.at());

  await confirmByPage(me.page, id);
  expect(new URL(me.page.url()).pathname, 'la même page est affichée').toBe(`/bookings/${id}`);
  expect(await scrapeBooking(me.page)).toMatchObject({ status: 'confirmed', cancelReason: null, canConfirm: false, canCancel: true });

  await cancelByPage(me.page, id);
  expect(new URL(me.page.url()).pathname, 'la même page est affichée').toBe(`/bookings/${id}`);
  expect(await scrapeBooking(me.page)).toMatchObject({ status: 'cancelled', cancelReason: 'client', canConfirm: false, canCancel: false });
  expect((await listRows(me.page, '/bookings')).map((r) => [r.id, r.status])).toEqual([[id, 'cancelled']]);
});

test('F6 le client annule une réservation pending', async ({ client, slots }) => {
  const me = await client();
  const b = slots.block(45);
  const id = await bookByPage(me.page, SVC.vidange, b.staffId, b.at());
  await cancelByPage(me.page, id);
  expect(await scrapeBooking(me.page)).toMatchObject({ status: 'cancelled', cancelReason: 'client', canConfirm: false, canCancel: false });
});

for (const who of ['staff', 'admin'] as const) {
  test(`F6 ${who} : voit la réservation d'un client, la confirme puis l'annule (motif staff)`, async ({ client, staff, admin, slots }) => {
    const me = await client();
    const b = slots.block(45);
    const id = await bookByPage(me.page, SVC.vidange, b.staffId, b.at(), CODE.valid);
    const actor = who === 'staff' ? await staff(1) : await admin();

    expect(await bookingPage(actor.page, id)).toMatchObject({
      status: 'pending', client: me.name, start: b.at(), end: b.at(45), price: 1990, discount: 498, total: 1492,
      code: CODE.valid, canConfirm: true, canCancel: true,
    });
    await confirmByPage(actor.page, id);
    expect(new URL(actor.page.url()).pathname).toBe(`/bookings/${id}`);
    expect(await scrapeBooking(actor.page)).toMatchObject({ status: 'confirmed', canConfirm: false, canCancel: true });
    await cancelByPage(actor.page, id);
    expect(await scrapeBooking(actor.page)).toMatchObject({ status: 'cancelled', cancelReason: 'staff', canConfirm: false, canCancel: false });
    // Le client voit le même état.
    expect(await bookingPage(me.page, id)).toMatchObject({ status: 'cancelled', cancelReason: 'staff', canConfirm: false, canCancel: false });
  });
}

/* ---------- Limites de temps ---------- */

test('F6 annulation par le client : admise jusqu\'à 24 h pile avant le début, plus ensuite', async ({ client, slots }) => {
  const me = await client();
  const api = await me.api();
  const b = slots.block(30);
  const late = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const onTime = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15) });
  await api.mustConfirm(onTime.id);

  // Une seconde après la limite de la première : bouton absent, 409 too_late.
  await setClock(b.ms() - DAY + 1000);
  expect(await bookingPage(me.page, late.id)).toMatchObject({ status: 'pending', canConfirm: true, canCancel: false });
  await expectApiError(await api.cancel(late.id), 409, 'too_late');
  expect((await api.mustGet(late.id)).status, 'rien n\'est modifié').toBe('pending');

  // À la limite exacte de la seconde (maintenant = début − 24 h) : bouton présent, annulation admise.
  await setClock(b.ms(15) - DAY);
  expect(await bookingPage(me.page, onTime.id)).toMatchObject({ status: 'confirmed', canCancel: true });
  await cancelByPage(me.page, onTime.id);
  expect(await scrapeBooking(me.page)).toMatchObject({ status: 'cancelled', cancelReason: 'client' });
});

test('F6 annulation par le personnel : admise jusqu\'à la seconde qui précède le début, plus au début', async ({ client, staff, slots }) => {
  const me = await client();
  const api = await me.api();
  const s = await staff(2);
  const staffApi = await s.api();
  const b = slots.block(30);
  const first = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const second = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15) });
  await api.mustConfirm(first.id);
  await api.mustConfirm(second.id);

  // Moins de 24 h avant : le client ne peut plus, le personnel si.
  await setClock(b.ms() - HOUR);
  expect(await bookingPage(me.page, first.id)).toMatchObject({ canCancel: false });
  expect(await bookingPage(s.page, first.id)).toMatchObject({ status: 'confirmed', canCancel: true });

  // Début atteint pour la première : bouton absent, 409 too_late.
  await setClock(b.ms());
  expect(await bookingPage(s.page, first.id)).toMatchObject({ status: 'confirmed', canConfirm: false, canCancel: false });
  await expectApiError(await staffApi.cancel(first.id), 409, 'too_late');
  expect((await api.mustGet(first.id)).status, 'rien n\'est modifié').toBe('confirmed');

  // Une seconde avant le début de la seconde : encore admis.
  await setClock(b.ms(15) - 1000);
  expect(await bookingPage(s.page, second.id)).toMatchObject({ canCancel: true });
  expect(await staffApi.mustCancel(second.id)).toMatchObject({ status: 'cancelled', cancel_reason: 'staff' });
});

test('F6 boutons du jeu : selon l\'état, le rôle et l\'heure', async ({ imported, staff, data }) => {
  const s = await staff();
  const view = async (page: typeof s.page, name: string) => bookingPage(page, data.case(name).id);
  const clientOf = async (name: string) => imported(data.case(name).client_id);

  // Confirmée, dans plus de 24 h.
  expect(await view((await clientOf('confirmed_far')).page, 'confirmed_far')).toMatchObject({ status: 'confirmed', canConfirm: false, canCancel: true });
  // Confirmée, dans moins de 24 h : le client ne peut plus annuler, le personnel si.
  expect(await view((await clientOf('confirmed_soon')).page, 'confirmed_soon')).toMatchObject({ status: 'confirmed', canConfirm: false, canCancel: false });
  expect(await view(s.page, 'confirmed_soon')).toMatchObject({ status: 'confirmed', canConfirm: false, canCancel: true });
  // Confirmée, passée : plus personne.
  expect(await view(s.page, 'confirmed_past')).toMatchObject({ status: 'confirmed', canConfirm: false, canCancel: false });
  // Annulées : le motif, et plus aucune action.
  for (const reason of ['client', 'staff', 'expired']) {
    expect(await view(s.page, `cancelled_${reason}`), `annulée, motif ${reason}`).toMatchObject({
      status: 'cancelled', cancelReason: reason, canConfirm: false, canCancel: false,
    });
  }
});

/* ---------- Réservations du jeu : ce que les fichiers disent, tel quel ---------- */

test('F6 réservations importées : montants repris tels quels, noms, prestation inactive', async ({ admin, data }) => {
  const a = await admin();
  for (const name of ['with_code', 'old_price', 'quoted_client', 'inactive_service', 'confirmed_past', 'rebooked', 'cancelled_then_rebooked']) {
    const b = data.case(name);
    expect(await bookingPage(a.page, b.id), `cas ${name}`).toMatchObject({
      status: b.status,
      cancelReason: b.cancel_reason,
      service: data.service(b.service_id).name,
      staff: data.user(b.staff_id).name,
      client: data.user(b.client_id).name,
      start: b.start,
      end: b.end,
      price: b.price_cents,
      discount: b.discount_cents,
      total: b.total_cents,
      code: data.codeById(b.code_id)?.code ?? '',
    });
  }
});

/* ---------- /bookings : la liste du client ---------- */

test('F6 /bookings : 60 réservations sur deux pages, triées par début puis identifiant', async ({ imported, data }) => {
  const owner = data.cases.clients.two_pages;
  const me = await imported(owner);
  const expected = byStartThenId(data.bookings.filter((b) => b.client_id === owner));
  expect(expected).toHaveLength(60);
  const { pages } = await allPages(me.page, '/bookings');
  expect(pages.map((p) => p.length), 'pages de 50 lignes au plus').toEqual([50, 10]);
  const rows = pages.flat();
  expect(rows.map((r) => r.id)).toEqual(expected.map((b) => b.id));
  expect(rows.map((r) => r.start)).toEqual(expected.map((b) => b.start));
  expect(rows.map((r) => r.total)).toEqual(expected.map((b) => b.total_cents));
  expect(rows.map((r) => r.service)).toEqual(expected.map((b) => data.service(b.service_id).name));
  expect(rows.map((r) => r.staff)).toEqual(expected.map((b) => data.user(b.staff_id).name));
  expect(new Set(rows.map((r) => r.client)), 'ses réservations seulement').toEqual(new Set([data.user(owner).name]));
});

test('F6 /bookings : 50 réservations tiennent sur une page, sans lien next-page', async ({ imported, data }) => {
  const owner = data.cases.clients.full_page;
  const me = await imported(owner);
  const { pages } = await allPages(me.page, '/bookings');
  expect(pages.map((p) => p.length)).toEqual([50]);
  expect(pages[0].map((r) => r.id)).toEqual(byStartThenId(data.bookings.filter((b) => b.client_id === owner)).map((b) => b.id));
});

test('F6 /bookings : aucune réservation, aucune ligne', async ({ imported, data }) => {
  const me = await imported(data.cases.clients.none);
  const { pages } = await allPages(me.page, '/bookings');
  expect(pages).toEqual([[]]);
});

test('F6 /bookings?status= : filtre par état, conservé par next-page', async ({ imported, data }) => {
  const owner = data.cases.clients.two_pages;
  const me = await imported(owner);
  const mine = byStartThenId(data.bookings.filter((b) => b.client_id === owner));
  // Les réservations confirmées du jeu ne changent jamais d'état pendant les tests.
  const confirmed = await allPages(me.page, '/bookings', { status: 'confirmed' });
  expect(confirmed.pages.flat().map((r) => r.id)).toEqual(mine.filter((b) => b.status === 'confirmed').map((b) => b.id));
  expect(confirmed.pages.flat().every((r) => r.status === 'confirmed')).toBe(true);
  for (const href of confirmed.nextHrefs) expect(new URL(href).searchParams.get('status'), 'next-page conserve le filtre').toBe('confirmed');

  // Les trois états se partagent la liste entière (une réservation pending du jeu a pu expirer depuis).
  const pending = (await allPages(me.page, '/bookings', { status: 'pending' })).pages.flat();
  const cancelled = (await allPages(me.page, '/bookings', { status: 'cancelled' })).pages.flat();
  expect(pending.every((r) => r.status === 'pending')).toBe(true);
  expect(cancelled.every((r) => r.status === 'cancelled')).toBe(true);
  expect([...confirmed.pages.flat(), ...pending, ...cancelled].map((r) => r.id).sort((x, y) => x - y)).toEqual(
    mine.map((b) => b.id).sort((x, y) => x - y),
  );
});

/* ---------- Concurrence ---------- */

test('F6 concurrence : douze créations simultanées du même créneau, une seule réussit', async ({ client, slots }) => {
  const apis: Api[] = [];
  for (let i = 0; i < 4; i++) apis.push(await (await client(`course${i}`)).api());
  const b = slots.block(45);
  const body = { service_id: SVC.vidange, staff_id: b.staffId, start: b.at() };
  const results = await Promise.all(Array.from({ length: 12 }, (_, i) => apis[i % apis.length].create(body)));

  const statuses = results.map((r) => r.status());
  expect(statuses.filter((s) => s === 201), `statuts : ${statuses.join(' ')}`).toHaveLength(1);
  expect(statuses.filter((s) => s === 409), `statuts : ${statuses.join(' ')}`).toHaveLength(11);
  for (const res of results.filter((r) => r.status() === 409)) await expectApiError(res, 409, 'slot_taken');
  // Une seule réservation existe sur ce créneau.
  const all = (await Promise.all(apis.map((api) => api.allBookings()))).flat(2);
  expect(all.filter((x) => x.start === b.at() && x.staff.id === b.staffId)).toHaveLength(1);
});

test('F6 concurrence : intervalles qui se chevauchent sans être égaux, une seule création réussit', async ({ client, slots }) => {
  const apis: Api[] = [];
  for (let i = 0; i < 3; i++) apis.push(await (await client(`course${i}`)).api());
  const b = slots.block(75);
  // [0, 45[, [15, 60[ et [30, 75[ se chevauchent deux à deux.
  const results = await Promise.all(
    Array.from({ length: 9 }, (_, i) => apis[i % 3].create({ service_id: SVC.vidange, staff_id: b.staffId, start: b.at((i % 3) * 15) })),
  );
  const statuses = results.map((r) => r.status());
  expect(statuses.filter((s) => s === 201), `statuts : ${statuses.join(' ')}`).toHaveLength(1);
  expect(statuses.filter((s) => s === 409), `statuts : ${statuses.join(' ')}`).toHaveLength(8);
});

test('F6 concurrence : un code ne dépasse jamais son nombre maximal d\'utilisations', async ({ admin, client, slots }) => {
  const a = await admin();
  const code = codeName('X');
  await createCode(a.page, { code, percent: 10, maxUses: 3 });
  const apis: Api[] = [];
  for (let i = 0; i < 3; i++) apis.push(await (await client(`course${i}`)).api());
  const b = slots.block(180);
  // Douze créneaux distincts : seul le code est disputé.
  const results = await Promise.all(
    Array.from({ length: 12 }, (_, i) =>
      apis[i % 3].create({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(i * 15), code }),
    ),
  );
  const statuses = results.map((r) => r.status());
  expect(statuses.filter((s) => s === 201), `statuts : ${statuses.join(' ')}`).toHaveLength(3);
  expect(statuses.filter((s) => s === 400), `statuts : ${statuses.join(' ')}`).toHaveLength(9);
  for (const res of results.filter((r) => r.status() === 400)) await expectApiError(res, 400, 'invalid_code');
  expect(await codeRow(a.page, code)).toMatchObject({ uses: '3', maxUses: '3' });
});
