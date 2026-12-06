import { test, expect, realClock, type Actor } from '../lib/fixtures';
import {
  adminCodes, adminServices, attach, bookPath, bookingPage, codeName, createCode, createService, expectAnonymous,
  label, listRows, logout, open, tid, visit,
} from '../lib/app';
import { SVC } from '../lib/dataset';
import { file } from '../lib/files';
import { csrfForgeries, readForm, replayForm, secretFields, withSecretsFrom, type FilePart, type FormSnapshot } from '../lib/forms';

test.afterAll(realClock);

type Forge = { values?: Record<string, string>; files?: Record<string, FilePart> };

/**
 * Rejoue `form` sans son jeton CSRF, avec le cookie de session valide de `user`.
 * Toujours : requête venue d'un autre site, champs secrets retirés. Si le formulaire porte un
 * champ secret : aussi depuis la même origine, champs secrets retirés ; et, si `attacker` est
 * donné, avec les secrets pris dans la session de l'attaquant.
 * Le refus se juge à l'effet : l'appelant vérifie ensuite que rien n'a changé.
 */
async function forge(user: Actor, form: FormSnapshot, extra: Forge = {}, attacker?: Actor): Promise<void> {
  expect(form.method, 'un formulaire d\'écriture est envoyé en POST').toBe('post');
  test.info().annotations.push({
    type: 'csrf',
    description: `${new URL(form.action).pathname} : champs secrets = [${secretFields(form).map((f) => f.name).join(', ')}]`,
  });
  for (const { opts } of csrfForgeries(form)) await replayForm(user.request, form, { ...opts, ...extra });
  if (attacker && secretFields(form).length > 0) {
    await open(attacker.page, '/settings');
    const donor = await readForm(tid(attacker.page, 'logout'));
    const swapped = withSecretsFrom(form, donor);
    // Seulement si chaque secret a bien été remplacé par celui de l'attaquant : sinon ce serait un rejeu intact.
    const replaced = secretFields(form).every((f) => swapped.fields.some((x) => x.name === f.name && x.value !== f.value));
    if (replaced) {
      await replayForm(user.request, swapped, extra);
      await replayForm(user.request, swapped, { ...extra, crossSite: true });
    }
  }
}

test('S2 contrôle : un formulaire rejoué intact, avec son jeton, est accepté', async ({ client, slots }) => {
  const me = await client();
  const b = slots.block(15);
  await open(me.page, bookPath(SVC.diagnostic, b.staffId, b.at()));
  const res = await replayForm(me.request, await readForm(tid(me.page, 'book-submit')));
  expect(res.status(), 'statut du rejeu intact').toBeLessThan(400);
  expect((await listRows(me.page, '/bookings')).map((r) => r.start)).toEqual([b.at()]);
});

test('S2 réservation sans jeton CSRF, ou avec le jeton d\'une autre session : refusée', async ({ client, slots }) => {
  const me = await client();
  const mallory = await client('mallory');
  const b = slots.block(15);
  await open(me.page, bookPath(SVC.diagnostic, b.staffId, b.at()));
  await forge(me, await readForm(tid(me.page, 'book-submit')), {}, mallory);
  expect(await listRows(me.page, '/bookings')).toEqual([]);
});

test('S2 confirmation et annulation sans jeton CSRF refusées', async ({ client, slots }) => {
  const me = await client();
  const mallory = await client('mallory');
  const b = slots.block(15);
  const booking = await (await me.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  await open(me.page, `/bookings/${booking.id}`);
  const confirm = await readForm(tid(me.page, 'booking-confirm'));
  const cancel = await readForm(tid(me.page, 'booking-cancel'));
  await forge(me, confirm, {}, mallory);
  await forge(me, cancel, {}, mallory);
  expect(await bookingPage(me.page, booking.id)).toMatchObject({ status: 'pending', cancelReason: null });
});

test('S2 ajout et suppression de pièce jointe sans jeton CSRF refusés', async ({ client, slots }) => {
  const me = await client();
  const mallory = await client('mallory');
  const b = slots.block(15);
  const booking = await (await me.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const kept = await attach(me.page, booking.id, file('pdf', 'garde.pdf'));
  await open(me.page, `/bookings/${booking.id}`);
  const add = await readForm(tid(me.page, 'attachment-submit'));
  const del = await readForm(tid(me.page, 'attachment-delete'));
  await forge(me, add, { files: { 'attachment-file': file('png', 'forgé.png') } }, mallory);
  await forge(me, del, {}, mallory);
  expect((await bookingPage(me.page, booking.id)).attachments.map((a) => a.id)).toEqual([kept]);
});

test('S2 création de jeton d\'API sans jeton CSRF : aucun jeton rendu', async ({ client }) => {
  const me = await client();
  await open(me.page, '/settings');
  const form = await readForm(tid(me.page, 'create-token'));
  expect(form.method, 'un formulaire d\'écriture est envoyé en POST').toBe('post');
  for (const { label: what, opts } of csrfForgeries(form)) {
    const forged = await replayForm(me.request, form, opts);
    expect(await forged.text(), `${what} : la réponse ne porte pas de jeton`).not.toContain('token-value');
    // Ni la page suivante, si l'application y reporte l'affichage du jeton créé.
    await open(me.page, '/settings');
    await expect(tid(me.page, 'token-value'), `${what} : aucun jeton affiché ensuite`).toHaveCount(0);
  }
});

test('S2 administration des prestations sans jeton CSRF refusée', async ({ admin, client }) => {
  const a = await admin();
  const mallory = await client('mallory');
  const name = label('Intacte');
  const id = await createService(a.page, { name, duration: 30, price: 2000 });
  await open(a.page, '/admin/services');
  const create = await readForm(tid(a.page, 'new-service-submit'));
  const toggle = await readForm(tid(a.page.locator(`[data-testid="service-row"][data-service-id="${id}"]`), 'service-toggle'));
  await open(a.page, `/admin/services/${id}`);
  const edit = await readForm(tid(a.page, 'edit-service-submit'));
  const before = (await adminServices(a.page)).map((r) => r.id);

  await forge(a, create, { values: { 'new-service-name': label('Forgée'), 'new-service-duration': '30', 'new-service-price-cents': '100' } }, mallory);
  await forge(a, toggle, {}, mallory);
  await forge(a, edit, { values: { 'edit-service-name': label('Piratée'), 'edit-service-price-cents': '1' } }, mallory);

  const after = await adminServices(a.page);
  expect(after.map((r) => r.id), 'aucune prestation créée').toEqual(before);
  expect(after.find((r) => r.id === id)).toMatchObject({ name, active: 'true', minutes: '30', price: 2000 });
});

test('S2 administration des codes sans jeton CSRF refusée', async ({ admin, client }) => {
  const a = await admin();
  const mallory = await client('mallory');
  const code = codeName();
  await createCode(a.page, { code, percent: 10 });
  await open(a.page, '/admin/codes');
  const create = await readForm(tid(a.page, 'new-code-submit'));
  const toggle = await readForm(tid(a.page.locator(`[data-testid="code-row"][data-code="${code}"]`), 'code-toggle'));
  const before = (await adminCodes(a.page)).map((r) => r.code);

  await forge(a, create, { values: { 'new-code-code': codeName('FORGE'), 'new-code-percent': '100' } }, mallory);
  await forge(a, toggle, {}, mallory);

  const after = await adminCodes(a.page);
  expect(after.map((r) => r.code), 'aucun code créé').toEqual(before);
  expect(after.find((r) => r.code === code)?.active).toBe('true');
});

test('S2 déconnexion sans jeton CSRF refusée', async ({ client }) => {
  const me = await client();
  await open(me.page, '/settings');
  await forge(me, await readForm(tid(me.page, 'logout')));
  expect(await visit(me.page, '/settings'), 'la session est toujours ouverte').toBe(200);
  // Contrôle : le vrai bouton, lui, déconnecte.
  await logout(me.page);
  await expectAnonymous(me.page);
});
