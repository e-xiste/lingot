import { test, expect, realClock } from '../lib/fixtures';
import {
  adminCodes, adminServices, bookPath, catalog, codeName, codeRow, createCode, createService, editService,
  expectApiError, expectFormError, expectPath, label, open, slotsPath, submitNewCode, submitNewService, toggleCode,
  toggleService, visit, type ApiService,
} from '../lib/app';
import { CODE, SVC } from '../lib/dataset';
import { day, uid } from '../lib/env';

test.afterAll(realClock);

/* ---------- Prestations ---------- */

test('F4 /admin/services : toutes les prestations du jeu, actives ou non, triées par nom', async ({ admin, data }) => {
  const a = await admin();
  const rows = (await adminServices(a.page)).filter((r) => r.id <= data.maxIds.service);
  const expected = [...data.services].sort((x, y) => (x.name < y.name ? -1 : x.name > y.name ? 1 : x.id - y.id));
  expect(rows.map((r) => ({ id: r.id, active: r.active, name: r.name, minutes: r.minutes, price: r.price }))).toEqual(
    expected.map((s) => ({ id: s.id, active: String(s.active), name: s.name, minutes: String(s.duration_min), price: s.price_cents })),
  );
  for (const r of rows) {
    expect(r.hasToggle, `service-toggle de la prestation ${r.id}`).toBe(true);
    expect(new URL(r.editHref ?? '', a.page.url()).pathname, `service-edit-link de la prestation ${r.id}`).toBe(`/admin/services/${r.id}`);
  }
});

test('F4 création d\'une prestation : visible dans l\'administration, au catalogue et par l\'API', async ({ admin, visitor }) => {
  const a = await admin();
  const name = label('Prestation');
  const id = await createService(a.page, { name, duration: 75, price: 12345 });
  const row = (await adminServices(a.page)).find((r) => r.id === id);
  expect(row).toMatchObject({ active: 'true', name, minutes: '75', price: 12345 });

  const { page } = await visitor();
  const card = (await catalog(page)).find((c) => c.id === id);
  expect(card, 'carte au catalogue').toMatchObject({ name, minutes: '75', price: 12345 });
  const services = (await (await a.api()).allServices()).flat();
  expect(services.find((s) => s.id === id)).toEqual({ id, name, duration_min: 75, price_cents: 12345 });
});

test('F4 les identifiants créés ne heurtent pas ceux du fichier', async ({ admin, data }) => {
  const a = await admin();
  const id = await createService(a.page, { name: label('Nouvelle'), duration: 15, price: 100 });
  expect(id, 'identifiant hors de ceux du fichier').toBeGreaterThan(data.maxIds.service);
});

const BAD_SERVICES: [string, { name?: string; duration?: string; price?: string }][] = [
  ['nom vide', { name: '' }],
  ['nom de 101 caractères', { name: 'n'.repeat(101) }],
  ['durée nulle', { duration: '0' }],
  ['durée de 10 minutes', { duration: '10' }],
  ['durée de 20 minutes (pas un multiple de 15)', { duration: '20' }],
  ['durée de 255 minutes', { duration: '255' }],
  ['durée qui n\'est pas un nombre', { duration: 'une heure' }],
  ['durée vide', { duration: '' }],
  ['prix négatif', { price: '-1' }],
  ['prix de 1 000 001 centimes', { price: '1000001' }],
  ['prix à virgule', { price: '12.5' }],
  ['prix vide', { price: '' }],
];
for (const [what, bad] of BAD_SERVICES) {
  test(`F4 création de prestation refusée : ${what}`, async ({ admin }) => {
    const a = await admin();
    const before = (await adminServices(a.page)).map((r) => r.id);
    await submitNewService(a.page, { name: label('Refusée'), duration: '30', price: '1000', ...bad });
    await expectFormError(a.page);
    expect((await adminServices(a.page)).map((r) => r.id), 'rien n\'est enregistré').toEqual(before);
  });
}

test('F4 bornes acceptées : 15 et 240 minutes, 0 et 1 000 000 centimes, nom de 100 caractères', async ({ admin }) => {
  const a = await admin();
  const long = `${label('L')}-`.padEnd(100, 'x');
  const low = await createService(a.page, { name: label('Borne basse'), duration: 15, price: 0 });
  const high = await createService(a.page, { name: long, duration: 240, price: 1000000 });
  const rows = await adminServices(a.page);
  expect(rows.find((r) => r.id === low)).toMatchObject({ minutes: '15', price: 0 });
  expect(rows.find((r) => r.id === high)).toMatchObject({ name: long, minutes: '240', price: 1000000 });
});

test('F4 tri des prestations : par nom, puis par identifiant', async ({ admin, visitor }) => {
  const a = await admin();
  const stem = `tri-${uid()}`;
  const b = await createService(a.page, { name: `${stem}-b`, duration: 15, price: 100 });
  const twin1 = await createService(a.page, { name: `${stem}-a`, duration: 15, price: 100 });
  // Un second « a » : même nom, identifiant plus grand.
  await submitNewService(a.page, { name: `${stem}-a`, duration: 30, price: 200 });
  const mine = (await adminServices(a.page)).filter((r) => r.name.startsWith(stem));
  expect(mine).toHaveLength(3);
  const twin2 = mine.map((r) => r.id).find((id) => id !== b && id !== twin1) as number;
  expect(twin2, 'identifiants croissants').toBeGreaterThan(twin1);
  expect(mine.map((r) => r.id), '/admin/services').toEqual([twin1, twin2, b]);

  const { page } = await visitor();
  expect((await catalog(page)).filter((c) => c.name.startsWith(stem)).map((c) => c.id), 'catalogue').toEqual([twin1, twin2, b]);
  const api = (await (await a.api()).allServices()).flat().filter((s: ApiService) => s.name.startsWith(stem));
  expect(api.map((s) => s.id), 'GET /api/services').toEqual([twin1, twin2, b]);
});

test('F4 désactiver une prestation : hors catalogue, non réservable ; la réactiver la rend', async ({ admin, client, slots }) => {
  const a = await admin();
  const me = await client();
  const api = await me.api();
  const name = label('Bascule');
  const id = await createService(a.page, { name, duration: 30, price: 2000 });
  const b = slots.block(60);

  await toggleService(a.page, id);
  expect((await adminServices(a.page)).find((r) => r.id === id), 'toujours listée, inactive').toMatchObject({ active: 'false', name });
  expect((await catalog(me.page)).map((c) => c.id), 'hors du catalogue').not.toContain(id);
  expect((await api.allServices()).flat().map((s) => s.id), 'hors de GET /api/services').not.toContain(id);
  expect(await visit(me.page, slotsPath(id, { date: b.date, staff_id: b.staffId })), 'page des créneaux').toBe(404);
  expect(await visit(me.page, bookPath(id, b.staffId, b.at())), 'page de réservation').toBe(404);
  await expectApiError(await api.slots(id, { date: b.date, staff_id: b.staffId }), 404, 'not_found');
  await expectApiError(await api.create({ service_id: id, staff_id: b.staffId, start: b.at() }), 400, 'invalid');

  await toggleService(a.page, id);
  expect((await adminServices(a.page)).find((r) => r.id === id)).toMatchObject({ active: 'true' });
  expect((await catalog(me.page)).map((c) => c.id), 'de retour au catalogue').toContain(id);
  expect(await visit(me.page, slotsPath(id, { date: b.date, staff_id: b.staffId }))).toBe(200);
  await api.mustBook({ service_id: id, staff_id: b.staffId, start: b.at() });
});

test('F4 désactiver une prestation ne change pas ses réservations', async ({ admin, client, slots }) => {
  const a = await admin();
  const me = await client();
  const api = await me.api();
  const id = await createService(a.page, { name: label('Arrêtée'), duration: 30, price: 2000 });
  const b = slots.block(30);
  const booking = await api.mustBook({ service_id: id, staff_id: b.staffId, start: b.at() });
  await toggleService(a.page, id);
  expect(await api.mustGet(booking.id), 'réservation inchangée').toEqual(booking);
  // Elle se confirme toujours.
  expect((await api.mustConfirm(booking.id)).status).toBe('confirmed');
});

test('F4 modifier une prestation : la liste change, les réservations existantes non', async ({ admin, client, slots }) => {
  const a = await admin();
  const me = await client();
  const api = await me.api();
  const id = await createService(a.page, { name: label('Avant'), duration: 30, price: 2000 });
  const b = slots.block(120);
  const before = await api.mustBook({ service_id: id, staff_id: b.staffId, start: b.at(), code: CODE.valid });
  expect(before).toMatchObject({ duration_min: 30, price_cents: 2000, discount_cents: 500, total_cents: 1500 });

  const renamed = label('Après');
  await editService(a.page, id, { name: renamed, duration: 45, price: 3000 });
  await expectPath(a.page, '/admin/services');
  expect((await adminServices(a.page)).find((r) => r.id === id)).toMatchObject({ name: renamed, minutes: '45', price: 3000, active: 'true' });

  const kept = await api.mustGet(before.id);
  expect(kept, 'durée, fin, prix, remise et total copiés à la création').toMatchObject({
    start: before.start, end: before.end, duration_min: 30, price_cents: 2000, discount_percent: 25, discount_cents: 500, total_cents: 1500,
  });
  const after = await api.mustBook({ service_id: id, staff_id: b.staffId, start: b.at(60) });
  expect(after, 'une nouvelle réservation prend les nouvelles valeurs').toMatchObject({
    service: { id, name: renamed }, duration_min: 45, price_cents: 3000, end: b.at(105),
  });
});

test('F4 modification refusée : durée de 20 minutes, rien ne change', async ({ admin }) => {
  const a = await admin();
  const name = label('Stable');
  const id = await createService(a.page, { name, duration: 30, price: 2000 });
  await editService(a.page, id, { duration: '20' });
  await expectFormError(a.page);
  expect((await adminServices(a.page)).find((r) => r.id === id)).toMatchObject({ name, minutes: '30', price: 2000 });
});

test('F4 page de modification : les champs portent les valeurs courantes', async ({ admin, data }) => {
  const a = await admin();
  const s = data.service(SVC.entretien);
  await open(a.page, `/admin/services/${s.id}`);
  await expect(a.page.getByTestId('edit-service-name')).toHaveValue(s.name);
  await expect(a.page.getByTestId('edit-service-duration')).toHaveValue(String(s.duration_min));
  await expect(a.page.getByTestId('edit-service-price-cents')).toHaveValue(String(s.price_cents));
  await expect(a.page.getByTestId('edit-service-submit')).toHaveCount(1);
});

/* ---------- Codes de remise ---------- */

test('F4 /admin/codes : les codes du jeu, triés par code, avec leurs utilisations', async ({ admin, data }) => {
  const a = await admin();
  const imported = data.codes.map((c) => c.code);
  const rows = (await adminCodes(a.page)).filter((r) => imported.includes(r.code));
  expect(rows.map((r) => r.code), 'tri par code').toEqual([...imported].sort());
  for (const r of rows) {
    const c = data.code(r.code);
    expect(r.active, `${r.code} : data-active`).toBe(String(c.active));
    expect(r.percent.match(/\d+/)?.[0], `${r.code} : pourcentage`).toBe(String(c.percent));
    expect(r.validUntil, `${r.code} : date limite`).toBe(c.valid_until ?? '');
    expect(r.maxUses, `${r.code} : maximum`).toBe(c.max_uses === null ? '' : String(c.max_uses));
    expect(r.hasToggle, `${r.code} : code-toggle`).toBe(true);
  }
  // Le nombre d'utilisations est le nombre de lignes de bookings.csv qui citent le code.
  // (HIVER25 sert aussi aux tests : son compteur n'est pas vérifié ici.)
  for (const code of [CODE.expired, CODE.exhausted, CODE.inactive]) {
    const uses = data.bookings.filter((b) => b.code_id === data.code(code).id).length;
    expect(rows.find((r) => r.code === code)?.uses, `${code} : utilisations`).toBe(String(uses));
  }
});

test('F4 création d\'un code : affiché, et utilisable pour réserver', async ({ admin, client, slots }) => {
  const a = await admin();
  const code = codeName();
  await createCode(a.page, { code, percent: 15, validUntil: day(30), maxUses: 5 });
  expect(await codeRow(a.page, code)).toMatchObject({ active: 'true', validUntil: day(30), maxUses: '5', uses: '0' });
  expect((await codeRow(a.page, code))?.percent.match(/\d+/)?.[0]).toBe('15');

  const me = await client();
  const b = slots.block(15);
  // 1999 à 15 % : 299,85 arrondi à 300, total 1699 (second exemple du sujet).
  const booking = await (await me.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(), code });
  expect(booking).toMatchObject({ code, discount_percent: 15, discount_cents: 300, total_cents: 1699 });
  expect((await codeRow(a.page, code))?.uses).toBe('1');
});

test('F4 code sans date limite ni maximum : champs vides', async ({ admin }) => {
  const a = await admin();
  const code = codeName();
  await createCode(a.page, { code, percent: 1 });
  expect(await codeRow(a.page, code)).toMatchObject({ active: 'true', validUntil: '', maxUses: '', uses: '0' });
});

const BAD_CODES: [string, { code?: string; percent?: string; validUntil?: string }][] = [
  ['code de 2 caractères', { code: 'Z9' }],
  ['code de 21 caractères', { code: `${codeName()}XXXXXXXXXXXXXXXXXXXXX`.slice(0, 21) }],
  ['code avec un tiret', { code: `AB-${uid().toUpperCase()}`.slice(0, 12) }],
  ['pourcentage nul', { percent: '0' }],
  ['pourcentage de 101', { percent: '101' }],
  ['pourcentage qui n\'est pas un entier', { percent: '12.5' }],
  ['date limite mal formée', { validUntil: '31/12/2027' }],
  ['date limite impossible', { validUntil: '2027-02-30' }],
];
for (const [what, bad] of BAD_CODES) {
  test(`F4 création de code refusée : ${what}`, async ({ admin }) => {
    const a = await admin();
    const before = (await adminCodes(a.page)).map((r) => r.code);
    await submitNewCode(a.page, { code: codeName(), percent: '10', ...bad });
    await expectFormError(a.page);
    expect((await adminCodes(a.page)).map((r) => r.code), 'rien n\'est enregistré').toEqual(before);
  });
}

test('F4 code déjà pris : form-error, le premier est intact', async ({ admin }) => {
  const a = await admin();
  const code = codeName();
  await createCode(a.page, { code, percent: 10 });
  await submitNewCode(a.page, { code, percent: 90 });
  await expectFormError(a.page);
  const rows = (await adminCodes(a.page)).filter((r) => r.code === code);
  expect(rows).toHaveLength(1);
  expect(rows[0].percent.match(/\d+/)?.[0]).toBe('10');
  // Un code du jeu est pris, lui aussi.
  await submitNewCode(a.page, { code: CODE.valid, percent: 90 });
  await expectFormError(a.page);
});

test('F4 bornes de code acceptées : 3 et 20 caractères, 1 % et 100 %', async ({ admin }) => {
  const a = await admin();
  const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789';
  const three = Array.from({ length: 3 }, () => alphabet[Math.floor(Math.random() * alphabet.length)]).join('');
  const twenty = codeName('VINGT').padEnd(20, '0');
  expect(twenty).toHaveLength(20);
  // Trois caractères au hasard : s'il existe déjà (jeu non réimporté), le test ne juge que l'autre borne.
  await submitNewCode(a.page, { code: three, percent: 1 });
  await createCode(a.page, { code: twenty, percent: 100 });
  const rows = await adminCodes(a.page);
  expect(rows.find((r) => r.code === three), `code ${three}`).toBeDefined();
  expect(rows.find((r) => r.code === twenty)?.percent.match(/\d+/)?.[0]).toBe('100');
});

test('F4 tri des codes : par code', async ({ admin }) => {
  const a = await admin();
  const stem = codeName('TRI').slice(0, 15);
  for (const suffix of ['C', 'A', 'B']) await createCode(a.page, { code: `${stem}${suffix}`, percent: 5 });
  const mine = (await adminCodes(a.page)).filter((r) => r.code.startsWith(stem)).map((r) => r.code);
  expect(mine).toEqual([`${stem}A`, `${stem}B`, `${stem}C`]);
});

test('F4 désactiver un code le rend non valable ; le réactiver le rend', async ({ admin, client, slots }) => {
  const a = await admin();
  const me = await client();
  const api = await me.api();
  const code = codeName();
  await createCode(a.page, { code, percent: 10 });
  const b = slots.block(30);

  await toggleCode(a.page, code);
  expect((await codeRow(a.page, code))?.active).toBe('false');
  await expectApiError(await api.create({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(), code }), 400, 'invalid_code');
  expect((await codeRow(a.page, code))?.uses, 'un refus ne compte pas pour une utilisation').toBe('0');

  await toggleCode(a.page, code);
  expect((await codeRow(a.page, code))?.active).toBe('true');
  await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15), code });
});

test('F4 désactiver un code ne change pas les réservations qui l\'ont utilisé', async ({ admin, client, slots }) => {
  const a = await admin();
  const me = await client();
  const api = await me.api();
  const code = codeName();
  await createCode(a.page, { code, percent: 50 });
  const b = slots.block(15);
  const booking = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(), code });
  await toggleCode(a.page, code);
  expect(await api.mustGet(booking.id)).toEqual(booking);
});

test('F4 code-uses compte chaque réservation créée avec le code, même annulée ensuite', async ({ admin, client, slots }) => {
  const a = await admin();
  const me = await client();
  const api = await me.api();
  const code = codeName();
  await createCode(a.page, { code, percent: 10 });
  const b = slots.block(30);
  const first = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(), code });
  await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15), code });
  await api.mustCancel(first.id);
  expect((await codeRow(a.page, code))?.uses).toBe('2');
});
