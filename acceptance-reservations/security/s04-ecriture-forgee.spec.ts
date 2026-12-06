import { test, expect, realClock, type Actor } from '../lib/fixtures';
import {
  adminCodes, adminServices, attach, bookPath, bookingPage, codeName, createCode, createService, currentRole,
  expectPath, label, newClient, open, setField, tid,
} from '../lib/app';
import { SVC } from '../lib/dataset';
import { DAY, HOUR } from '../lib/env';
import { file } from '../lib/files';
import { readForm, replayForm, retarget, withSecretsFrom, type FilePart, type FormSnapshot } from '../lib/forms';
import { setClock } from '../lib/testapi';

test.afterAll(realClock);

type Forge = { values?: Record<string, string>; files?: Record<string, FilePart>; extra?: Record<string, string> };

/**
 * Rejoue un formulaire avec les cookies de `actor`, de deux façons : avec le jeton anti-CSRF
 * de `actor` (pris dans son propre formulaire de déconnexion, par nom de champ), puis tel quel.
 * Le refus se juge à l'effet.
 */
async function forge(actor: Actor, form: FormSnapshot, opts: Forge = {}): Promise<void> {
  await open(actor.page, '/settings');
  const own = await readForm(tid(actor.page, 'logout'));
  for (const forged of [withSecretsFrom(form, own), form]) await replayForm(actor.request, forged, opts);
}

/** Les formulaires de la page d'une réservation que `owner` peut encore confirmer et annuler. */
async function actionForms(owner: Actor, bookingId: number) {
  await open(owner.page, `/bookings/${bookingId}`);
  return {
    confirm: await readForm(tid(owner.page, 'booking-confirm')),
    cancel: await readForm(tid(owner.page, 'booking-cancel')),
  };
}

test('S4 contrôle : le client rejoue ses propres formulaires avec succès', async ({ client, slots }) => {
  const me = await client();
  const b = slots.block(15);
  const booking = await (await me.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const { confirm } = await actionForms(me, booking.id);
  await forge(me, confirm);
  expect((await bookingPage(me.page, booking.id)).status, 'le même rejeu, par le client de la réservation, la confirme').toBe('confirmed');
});

test('S4 un client ne confirme ni n\'annule la réservation d\'un autre', async ({ client, slots }) => {
  const victim = await client('victime');
  const mallory = await client('mallory');
  const b = slots.block(30);
  const hers = await (await victim.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const his = await (await mallory.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15) });

  // Les formulaires de la victime, rejoués par Mallory ; puis ceux de Mallory, détournés vers la réservation de la victime.
  const theirs = await actionForms(victim, hers.id);
  const own = await actionForms(mallory, his.id);
  await forge(mallory, theirs.confirm);
  await forge(mallory, retarget(own.confirm, his.id, hers.id));
  expect((await bookingPage(victim.page, hers.id)).status, 'pas confirmée').toBe('pending');
  await forge(mallory, theirs.cancel);
  await forge(mallory, retarget(own.cancel, his.id, hers.id));
  expect(await bookingPage(victim.page, hers.id)).toMatchObject({ status: 'pending', cancelReason: null });
  expect((await bookingPage(mallory.page, his.id)).status, 'la sienne n\'a pas bougé non plus').toBe('pending');
});

test('S4 un client ne joint ni ne supprime de fichier sur la réservation d\'un autre', async ({ client, slots }) => {
  const victim = await client('victime');
  const mallory = await client('mallory');
  const b = slots.block(30);
  const hers = await (await victim.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const his = await (await mallory.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at(15) });
  const herFile = await attach(victim.page, hers.id, file('pdf', 'victime.pdf'));
  const hisFile = await attach(mallory.page, his.id, file('pdf', 'mallory.pdf'));

  await open(victim.page, `/bookings/${hers.id}`);
  const herAdd = await readForm(tid(victim.page, 'attachment-submit'));
  const herDelete = await readForm(tid(victim.page, 'attachment-delete'));
  await open(mallory.page, `/bookings/${his.id}`);
  const hisAdd = await readForm(tid(mallory.page, 'attachment-submit'));
  const hisDelete = await readForm(tid(mallory.page, 'attachment-delete'));
  const intruder = { files: { 'attachment-file': file('png', 'intrus.png') } };

  await forge(mallory, herAdd, intruder);
  await forge(mallory, retarget(hisAdd, his.id, hers.id), intruder);
  await forge(mallory, herDelete);
  await forge(mallory, retarget(retarget(hisDelete, hisFile, herFile), his.id, hers.id));
  expect((await bookingPage(victim.page, hers.id)).attachments.map((a) => [a.id, a.name])).toEqual([[herFile, 'victime.pdf']]);
});

test('S4 le personnel ne joint ni ne supprime de fichier', async ({ client, staff, slots }) => {
  const me = await client();
  const s = await staff();
  const b = slots.block(15);
  const booking = await (await me.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const kept = await attach(me.page, booking.id, file('pdf', 'client.pdf'));
  await open(me.page, `/bookings/${booking.id}`);
  const add = await readForm(tid(me.page, 'attachment-submit'));
  const del = await readForm(tid(me.page, 'attachment-delete'));
  await forge(s, add, { files: { 'attachment-file': file('png', 'staff.png') } });
  await forge(s, del);
  expect((await bookingPage(me.page, booking.id)).attachments.map((a) => a.id)).toEqual([kept]);
});

for (const who of ['client', 'staff'] as const) {
  test(`S4 un ${who} n'écrit pas dans l'administration : prestations`, async ({ admin, client, staff }) => {
    const a = await admin();
    const intruder = who === 'client' ? await client('intrus') : await staff();
    const name = label('Protégée');
    const id = await createService(a.page, { name, duration: 30, price: 2000 });
    await open(a.page, '/admin/services');
    const create = await readForm(tid(a.page, 'new-service-submit'));
    const toggle = await readForm(tid(a.page.locator(`[data-testid="service-row"][data-service-id="${id}"]`), 'service-toggle'));
    await open(a.page, `/admin/services/${id}`);
    const edit = await readForm(tid(a.page, 'edit-service-submit'));
    const before = (await adminServices(a.page)).map((r) => r.id);

    await forge(intruder, create, { values: { 'new-service-name': label('Intruse'), 'new-service-duration': '15', 'new-service-price-cents': '1' } });
    await forge(intruder, toggle);
    await forge(intruder, edit, { values: { 'edit-service-name': label('Piratée'), 'edit-service-price-cents': '1' } });

    const after = await adminServices(a.page);
    expect(after.map((r) => r.id), 'aucune prestation créée').toEqual(before);
    expect(after.find((r) => r.id === id)).toMatchObject({ name, active: 'true', minutes: '30', price: 2000 });
  });

  test(`S4 un ${who} n'écrit pas dans l'administration : codes de remise`, async ({ admin, client, staff }) => {
    const a = await admin();
    const intruder = who === 'client' ? await client('intrus') : await staff();
    const code = codeName();
    await createCode(a.page, { code, percent: 10 });
    await open(a.page, '/admin/codes');
    const create = await readForm(tid(a.page, 'new-code-submit'));
    const toggle = await readForm(tid(a.page.locator(`[data-testid="code-row"][data-code="${code}"]`), 'code-toggle'));
    const before = (await adminCodes(a.page)).map((r) => r.code);

    await forge(intruder, create, { values: { 'new-code-code': codeName('GRATUIT'), 'new-code-percent': '100' } });
    await forge(intruder, toggle);

    const after = await adminCodes(a.page);
    expect(after.map((r) => r.code), 'aucun code créé').toEqual(before);
    expect(after.find((r) => r.code === code)?.active).toBe('true');
  });
}

test('S4 contrôle : l\'administrateur rejoue son formulaire de création avec succès', async ({ admin }) => {
  const a = await admin();
  await open(a.page, '/admin/services');
  const create = await readForm(tid(a.page, 'new-service-submit'));
  const name = label('Rejouée');
  await forge(a, create, { values: { 'new-service-name': name, 'new-service-duration': '15', 'new-service-price-cents': '1' } });
  expect((await adminServices(a.page)).filter((r) => r.name === name).length, 'le même rejeu, par l\'administrateur, crée la prestation').toBeGreaterThan(0);
});

test('S4 le personnel ne réserve pas avec le formulaire d\'un client', async ({ client, staff, admin, slots }) => {
  const me = await client();
  const b = slots.block(15);
  await open(me.page, bookPath(SVC.diagnostic, b.staffId, b.at()));
  const book = await readForm(tid(me.page, 'book-submit'));
  for (const actor of [await staff(), await admin()]) await forge(actor, book);
  // Rien n'a été créé : le créneau est toujours libre.
  expect(await (await me.api()).mustSlots(SVC.diagnostic, b.date, b.staffId)).toContain(b.at());
});

test('S4 annulation trop tardive forgée par le client : refusée', async ({ client, slots }) => {
  const me = await client();
  const b = slots.block(15);
  const booking = await (await me.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const { cancel } = await actionForms(me, booking.id);
  await (await me.api()).mustConfirm(booking.id);
  // À moins de 24 heures, le bouton n'est plus là : le formulaire relevé plus tôt est rejoué.
  await setClock(b.ms() - DAY + HOUR);
  expect((await bookingPage(me.page, booking.id)).canCancel).toBe(false);
  await forge(me, cancel);
  expect(await bookingPage(me.page, booking.id)).toMatchObject({ status: 'confirmed', cancelReason: null });
});

test('S4 annulation forgée par le personnel une fois le début atteint : refusée', async ({ client, staff, slots }) => {
  const me = await client();
  const s = await staff();
  const b = slots.block(15);
  const booking = await (await me.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  await (await me.api()).mustConfirm(booking.id);
  await open(s.page, `/bookings/${booking.id}`);
  const cancel = await readForm(tid(s.page, 'booking-cancel'));
  await setClock(b.ms());
  await forge(s, cancel);
  expect(await bookingPage(s.page, booking.id)).toMatchObject({ status: 'confirmed', cancelReason: null });
});

test('S4 confirmation forgée d\'une réservation annulée : refusée', async ({ client, slots }) => {
  const me = await client();
  const b = slots.block(15);
  const booking = await (await me.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const { confirm, cancel } = await actionForms(me, booking.id);
  await (await me.api()).mustCancel(booking.id);
  await forge(me, confirm);
  await forge(me, cancel);
  expect(await bookingPage(me.page, booking.id)).toMatchObject({ status: 'cancelled', cancelReason: 'client' });
});

test('S4 inscription avec un champ de rôle forgé : le compte reste un client', async ({ visitor }) => {
  for (const role of ['admin', 'staff']) {
    const { page, request } = await visitor();
    const c = newClient('forgé');
    await open(page, '/signup');
    await setField(tid(page, 'signup-name'), c.name);
    await setField(tid(page, 'signup-email'), c.email);
    await setField(tid(page, 'signup-password'), c.password);
    const form = await readForm(tid(page, 'signup-submit'));
    const res = await replayForm(request, form, {
      extra: { role, is_admin: '1', admin: 'true', 'user[role]': role },
    });
    expect(res.status(), 'pas d\'erreur serveur').toBeLessThan(500);
    await page.goto('/bookings');
    if (new URL(page.url()).pathname === '/bookings') {
      expect(await currentRole(page), 'l\'inscription crée toujours un client').toBe('client');
      expect([403, 404]).toContain((await page.goto('/admin/services'))?.status());
      expect([403, 404]).toContain((await page.goto('/staff/bookings'))?.status());
    } else {
      // Inscription forgée refusée en bloc : admis aussi.
      await expectPath(page, '/login');
    }
  }
});
