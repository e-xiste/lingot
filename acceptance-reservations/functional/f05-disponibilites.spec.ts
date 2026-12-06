import { test, expect, realClock } from '../lib/fixtures';
import {
  bookPath, expectApiError, expectFormError, expectNoFormError, open, scrapeSlots, setField, slotStarts, slotsPath,
  submit, tid, visit,
} from '../lib/app';
import { SVC } from '../lib/dataset';
import { MIN, REF_MS, at, day, iso } from '../lib/env';
import { setClock } from '../lib/testapi';
import type { StaffDay } from '../lib/slots';

test.afterAll(realClock);

/** Tous les débuts d'une journée vide pour une durée : de 09:00 à 18:00 moins la durée, par quart d'heure. */
function fullDay(d: { ms(time: string): number }, durationMin: number): string[] {
  const out: string[] = [];
  for (let s = d.ms('09:00'); s + durationMin * MIN <= d.ms('18:00'); s += 15 * MIN) out.push(iso(s));
  return out;
}

const without = (all: string[], d: StaffDay, ...times: string[]) => all.filter((s) => !times.map((t) => d.at(t)).includes(s));

test('F5 journée vide : tous les quarts d\'heure de 09:00 à 18:00 moins la durée (page et API)', async ({ client, slots }) => {
  const me = await client();
  const api = await me.api();
  const d = slots.day();
  for (const [service, duration, count, last] of [
    [SVC.diagnostic, 15, 36, '17:45'],
    [SVC.vidange, 45, 34, '17:15'],
    [SVC.montage, 240, 21, '14:00'],
  ] as const) {
    const expected = fullDay(d, duration);
    expect(expected).toHaveLength(count);
    expect(expected[0]).toBe(d.at('09:00'));
    expect(expected[expected.length - 1]).toBe(d.at(last));
    expect(await api.mustSlots(service, d.date, d.staffId), `API, ${duration} minutes`).toEqual(expected);
    expect(await slotStarts(me.page, service, d.date, d.staffId), `page, ${duration} minutes`).toEqual(expected);
  }
});

test('F5 page des créneaux : éléments, liste du personnel, liens vers la page de réservation', async ({ client, slots, data }) => {
  const me = await client();
  const d = slots.day();
  await open(me.page, slotsPath(SVC.vidange, { date: d.date, staff_id: d.staffId }));
  await expect(tid(me.page, 'service-name')).toHaveText(data.service(SVC.vidange).name);
  await expect(tid(me.page, 'slots-date')).toHaveCount(1);
  await expect(tid(me.page, 'slots-submit')).toHaveCount(1);
  const options = await tid(me.page, 'slots-staff').evaluate((el) => Array.from((el as HTMLSelectElement).options).map((o) => o.value));
  expect(options.filter((v) => v !== '').map(Number).sort((a, b) => a - b), 'valeurs : identifiants des staff').toEqual(data.staff.map((u) => u.id));
  await expectNoFormError(me.page);

  const links = await scrapeSlots(me.page);
  expect(links.map((l) => l.start)).toEqual(fullDay(d, 45));
  for (const link of links) {
    const url = new URL(link.href ?? '', me.page.url());
    expect(url.pathname).toBe(`/services/${SVC.vidange}/book`);
    expect(url.searchParams.get('staff_id')).toBe(String(d.staffId));
    expect(url.searchParams.get('start')).toBe(link.start);
  }
});

test('F5 slots-submit recharge la page avec la date et le membre du personnel choisis', async ({ client, slots }) => {
  const me = await client();
  const api = await me.api();
  const from = slots.day();
  const to = slots.day();
  // Une réservation distingue la journée d'arrivée de toute autre.
  await api.mustBook({ service_id: SVC.montage, staff_id: to.staffId, start: to.at('09:00') });
  await open(me.page, slotsPath(SVC.montage, { date: from.date, staff_id: from.staffId }));
  await setField(tid(me.page, 'slots-date'), to.date);
  await setField(tid(me.page, 'slots-staff'), String(to.staffId));
  await submit(me.page, tid(me.page, 'slots-submit'));
  expect((await scrapeSlots(me.page)).map((l) => l.start)).toEqual(
    fullDay(to, 240).filter((s) => Date.parse(s) >= to.ms('13:00')),
  );
});

test('F5 un créneau qui chevauche une réservation n\'est pas libre ; ceux qui la touchent le sont', async ({ client, slots }) => {
  const me = await client();
  const api = await me.api();
  const d = slots.day();
  await api.mustBook({ service_id: SVC.vidange, staff_id: d.staffId, start: d.at('10:00') }); // [10:00, 10:45[

  // 45 minutes : 09:15 finit à 10:00 (touche), 10:45 commence à la fin (touche).
  const for45 = without(fullDay(d, 45), d, '09:30', '09:45', '10:00', '10:15', '10:30');
  expect(for45).toContain(d.at('09:15'));
  expect(for45).toContain(d.at('10:45'));
  expect(await api.mustSlots(SVC.vidange, d.date, d.staffId), 'API, 45 minutes').toEqual(for45);
  expect(await slotStarts(me.page, SVC.vidange, d.date, d.staffId), 'page, 45 minutes').toEqual(for45);
  // 15 minutes : seuls les trois quarts d'heure occupés manquent.
  expect(await api.mustSlots(SVC.diagnostic, d.date, d.staffId), 'API, 15 minutes').toEqual(
    without(fullDay(d, 15), d, '10:00', '10:15', '10:30'),
  );
  // 240 minutes : tout début de 06:15 à 10:30 chevaucherait ; restent 10:45 à 14:00.
  expect(await api.mustSlots(SVC.montage, d.date, d.staffId), 'API, 240 minutes').toEqual(
    fullDay(d, 240).filter((s) => Date.parse(s) >= d.ms('10:45')),
  );
});

test('F5 pending et confirmed occupent le créneau, cancelled le libère', async ({ client, slots }) => {
  const me = await client();
  const api = await me.api();
  const d = slots.day();
  const all = fullDay(d, 15);
  const booking = await api.mustBook({ service_id: SVC.diagnostic, staff_id: d.staffId, start: d.at('11:00') });
  expect(await api.mustSlots(SVC.diagnostic, d.date, d.staffId), 'pending').toEqual(without(all, d, '11:00'));
  await api.mustConfirm(booking.id);
  expect(await api.mustSlots(SVC.diagnostic, d.date, d.staffId), 'confirmed').toEqual(without(all, d, '11:00'));
  await api.mustCancel(booking.id);
  expect(await api.mustSlots(SVC.diagnostic, d.date, d.staffId), 'cancelled').toEqual(all);
  expect(await slotStarts(me.page, SVC.diagnostic, d.date, d.staffId), 'cancelled, page').toEqual(all);
});

test('F5 l\'occupation est propre à chaque membre du personnel', async ({ client, slots }) => {
  const me = await client();
  const api = await me.api();
  const d = slots.calendarDay();
  const [first, second] = d.staffIds;
  await api.mustBook({ service_id: SVC.entretien, staff_id: first, start: d.at('15:00') });
  expect(await api.mustSlots(SVC.entretien, d.date, second), 'un autre membre du personnel reste libre').toEqual(fullDay(d, 60));
  expect(await api.mustSlots(SVC.entretien, d.date, first)).not.toContain(d.at('15:00'));
});

test('F5 un créneau n\'est libre que si son début est strictement postérieur à maintenant', async ({ client, slots }) => {
  const me = await client();
  const api = await me.api();
  const d = slots.day();
  const all = fullDay(d, 15);

  await setClock(d.ms('09:59:59'));
  const before = all.filter((s) => Date.parse(s) >= d.ms('10:00'));
  expect(await api.mustSlots(SVC.diagnostic, d.date, d.staffId), 'à 09:59:59, 10:00 est encore libre').toEqual(before);
  expect(await slotStarts(me.page, SVC.diagnostic, d.date, d.staffId), 'page, à 09:59:59').toEqual(before);

  await setClock(d.ms('10:00'));
  const after = all.filter((s) => Date.parse(s) >= d.ms('10:15'));
  expect(await api.mustSlots(SVC.diagnostic, d.date, d.staffId), 'à 10:00:00, 10:00 ne l\'est plus').toEqual(after);
  expect(await slotStarts(me.page, SVC.diagnostic, d.date, d.staffId), 'page, à 10:00:00').toEqual(after);

  await setClock(d.ms('18:00'));
  expect(await api.mustSlots(SVC.diagnostic, d.date, d.staffId), 'journée finie').toEqual([]);
});

test('F5 fenêtre de réservation : aujourd\'hui + 60 jours est le dernier jour', async ({ client, data }) => {
  const me = await client();
  const api = await me.api();
  // Le jour +60 n'est lu que par ce test chez ce membre du personnel : personne n'y réserve auprès de lui.
  const staffId = data.staff[1].id;
  const last = { ms: (t: string) => at(60, t) };
  expect(await api.mustSlots(SVC.vidange, day(60), staffId), 'API, jour +60').toEqual(fullDay(last, 45));
  expect(await slotStarts(me.page, SVC.vidange, day(60), staffId), 'page, jour +60').toEqual(fullDay(last, 45));
  await expectNoFormError(me.page);

  await expectApiError(await api.slots(SVC.vidange, { date: day(61), staff_id: staffId }), 400, 'invalid');
  await me.page.goto(slotsPath(SVC.vidange, { date: day(61), staff_id: staffId }));
  await expectFormError(me.page);
  await expect(tid(me.page, 'slot-link')).toHaveCount(0);
});

test('F5 la fenêtre suit l\'horloge', async ({ client, data }) => {
  const me = await client();
  const api = await me.api();
  const staffId = data.staff[1].id;
  // Dix jours plus tard, le jour +61 d'aujourd'hui est dans la fenêtre, le jour +71 n'y est pas.
  await setClock(REF_MS + 10 * 86_400_000);
  expect(await api.mustSlots(SVC.montage, day(70), staffId), 'jour +70 : dernier jour').toHaveLength(21);
  await expectApiError(await api.slots(SVC.montage, { date: day(71), staff_id: staffId }), 400, 'invalid');
});

test('F5 date passée : aucun créneau', async ({ client, data }) => {
  const me = await client();
  const api = await me.api();
  const staffId = data.staff[0].id;
  // Le sujet ne dit pas si une date passée est « hors de la fenêtre » (erreur) ou seulement sans
  // créneau libre (condition 3) : les deux sont admis, mais aucun créneau n'est proposé.
  const res = await api.slots(SVC.vidange, { date: day(-3), staff_id: staffId });
  if (res.status() === 200) expect(await res.json()).toEqual({ slots: [] });
  else await expectApiError(res, 400, 'invalid');
  await me.page.goto(slotsPath(SVC.vidange, { date: day(-3), staff_id: staffId }));
  await expect(tid(me.page, 'slot-link')).toHaveCount(0);
});

for (const [what, date] of [
  ['mois sur un chiffre', '2027-4-05'],
  ['jour/mois/année', '05/04/2027'],
  ['date impossible', '2027-02-30'],
  ['texte', 'demain'],
  ['instant complet', '2027-04-05T10:00:00Z'],
] as const) {
  test(`F5 date mal formée (${what}) : form-error sans créneau, 400 invalid par l'API`, async ({ client, data }) => {
    const me = await client();
    const staffId = data.staff[0].id;
    await expectApiError(await (await me.api()).slots(SVC.vidange, { date, staff_id: staffId }), 400, 'invalid');
    await me.page.goto(slotsPath(SVC.vidange, { date, staff_id: staffId }));
    await expectFormError(me.page);
    await expect(tid(me.page, 'slot-link')).toHaveCount(0);
  });
}

test('F5 staff_id qui ne désigne pas un staff : form-error sans créneau, 400 invalid par l\'API', async ({ client, data }) => {
  const me = await client();
  const api = await me.api();
  const date = day(20);
  const others: [string, string | number][] = [
    ['l\'administrateur', data.admin.id],
    ['un client', data.clients[0].id],
    ['un identifiant inconnu', 2_000_000_000],
    ['un texte', 'camille'],
  ];
  for (const [what, staffId] of others) {
    await expectApiError(await api.slots(SVC.vidange, { date, staff_id: staffId }), 400, 'invalid');
    await me.page.goto(slotsPath(SVC.vidange, { date, staff_id: staffId }));
    await expect(tid(me.page, 'form-error').first(), `form-error pour ${what}`).toHaveText(/\S/);
    await expect(tid(me.page, 'slot-link'), `aucun créneau pour ${what}`).toHaveCount(0);
  }
});

test('F5 API : date et staff_id sont obligatoires', async ({ client, data }) => {
  const api = await (await client()).api();
  await expectApiError(await api.slots(SVC.vidange, { staff_id: data.staff[0].id }), 400, 'invalid');
  await expectApiError(await api.slots(SVC.vidange, { date: day(20) }), 400, 'invalid');
});

test('F5 prestation inactive ou inexistante : 404 sur les deux pages et par l\'API', async ({ client, data }) => {
  const me = await client();
  const api = await me.api();
  const staffId = data.staff[0].id;
  for (const id of [SVC.inactive, 2_000_000_000]) {
    expect(await visit(me.page, slotsPath(id, { date: day(20), staff_id: staffId })), `créneaux de la prestation ${id}`).toBe(404);
    expect(await visit(me.page, bookPath(id, staffId, iso(at(20, '10:00')))), `réservation de la prestation ${id}`).toBe(404);
    await expectApiError(await api.slots(id, { date: day(20), staff_id: staffId }), 404, 'not_found');
  }
});

test('F5 page sans paramètre : aujourd\'hui, et le staff de plus petit identifiant', async ({ client, data }) => {
  const me = await client();
  const first = data.staff[0];
  // Aujourd'hui, le jeu ne porte que des réservations confirmées, qu'aucun test ne touche.
  const expected = data.freeSlots(45, first.id, day(0), REF_MS);
  expect(expected.length, 'le jeu occupe une partie de la journée').toBeLessThan(34);
  await open(me.page, slotsPath(SVC.vidange));
  expect((await scrapeSlots(me.page)).map((l) => l.start)).toEqual(expected);
  // Même liste avec les paramètres écrits.
  expect(await slotStarts(me.page, SVC.vidange, day(0), first.id)).toEqual(expected);
});
