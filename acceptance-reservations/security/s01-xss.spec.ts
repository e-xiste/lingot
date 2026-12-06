import type { Page } from '@playwright/test';
import { test, expect, realClock, type Visitor } from '../lib/fixtures';
import {
  attach, bookPath, bookingPage, createService, norm, setField, slotsPath, submit, submitAttachment, tid,
} from '../lib/app';
import { SVC } from '../lib/dataset';
import { uid } from '../lib/env';
import { file } from '../lib/files';

test.afterAll(realClock);

// Deux charges par champ. Un script qui s'exécute pose window.__xss.
const PAYLOADS = ['<script>window.__xss=1</script>', '"><img src=x onerror="window.__xss=1">'];
const KIND = ['<script>', '"><img onerror=...>'];

/** Aucun script exécuté, aucun élément ni attribut injecté dans la page courante. */
async function expectNoInjection(page: Page, where: string): Promise<void> {
  const found = await page.evaluate(() => ({
    executed: (window as unknown as { __xss?: number }).__xss !== undefined,
    scripts: Array.from(document.querySelectorAll('script')).filter((s) => (s.textContent ?? '').includes('__xss')).length,
    images: document.querySelectorAll('img[src="x"]').length,
    handlers: Array.from(document.querySelectorAll('*')).filter((e) =>
      Array.from(e.attributes).some((a) => a.name.toLowerCase().startsWith('on') && a.value.includes('__xss')),
    ).length,
  }));
  expect(found, `injection sur ${where}`).toEqual({ executed: false, scripts: 0, images: 0, handlers: 0 });
}

async function texts(page: Page, testid: string): Promise<string[]> {
  return tid(page, testid).evaluateAll((els) => els.map((e) => (e.textContent ?? '').replace(/\s+/g, ' ').trim()));
}

/** Les mêmes cookies dans un navigateur où JavaScript est actif : un script injecté s'y exécuterait. */
async function withScripts(
  visitor: (opts?: { javaScript?: boolean; storageState?: Awaited<ReturnType<Visitor['context']['storageState']>> }) => Promise<Visitor>,
  from: Visitor,
): Promise<{ page: Page; dialogs: string[] }> {
  const { page } = await visitor({ javaScript: true, storageState: await from.context.storageState() });
  const dialogs: string[] = [];
  page.on('dialog', (d) => { dialogs.push(d.message()); void d.dismiss(); });
  return { page, dialogs };
}

for (const [i, payload] of PAYLOADS.entries()) {
  test(`S1 nom de client contenant ${KIND[i]} affiché comme texte`, async ({ client, staff, visitor, slots }) => {
    const mark = uid();
    const name = `${payload} ${mark}`;
    const me = await client('xss', name);
    const b = slots.block(15);
    const booking = await (await me.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
    expect(booking.client.name, 'l\'API rend le nom tel quel').toBe(name);

    const mine = await withScripts(visitor, me);
    await mine.page.goto('/bookings');
    expect(await texts(mine.page, 'booking-client')).toEqual([norm(name)]);
    await expectNoInjection(mine.page, '/bookings');
    await mine.page.goto(`/bookings/${booking.id}`);
    expect(await texts(mine.page, 'booking-client')).toEqual([norm(name)]);
    await expectNoInjection(mine.page, 'la page de la réservation');
    await mine.page.goto('/settings');
    await expectNoInjection(mine.page, '/settings');

    const theirs = await withScripts(visitor, await staff());
    await theirs.page.goto(`/staff/bookings?q=${mark}`);
    expect(await texts(theirs.page, 'booking-client')).toEqual([norm(name)]);
    await expectNoInjection(theirs.page, '/staff/bookings');
    await theirs.page.goto(`/bookings/${booking.id}`);
    expect(await texts(theirs.page, 'booking-client')).toEqual([norm(name)]);
    await expectNoInjection(theirs.page, 'la page de la réservation, vue par le personnel');
    await theirs.page.goto(`/staff/planning?date=${b.date}&staff_id=${b.staffId}`);
    await expectNoInjection(theirs.page, '/staff/planning');
    expect([...mine.dialogs, ...theirs.dialogs]).toEqual([]);
  });

  test(`S1 nom de prestation contenant ${KIND[i]} affiché comme texte`, async ({ admin, client, visitor, slots }) => {
    const a = await admin();
    const name = `${payload} ${uid()}`;
    const id = await createService(a.page, { name, duration: 15, price: 500 });
    const me = await client();
    const b = slots.block(15);
    const booking = await (await me.api()).mustBook({ service_id: id, staff_id: b.staffId, start: b.at() });
    expect(booking.service.name, 'l\'API rend le nom tel quel').toBe(name);

    const anonymous = await visitor({ javaScript: true });
    await anonymous.page.goto('/');
    const card = anonymous.page.locator(`[data-testid="service-card"][data-service-id="${id}"]`);
    await expect(tid(card, 'service-name')).toHaveText(norm(name));
    await expectNoInjection(anonymous.page, 'la page publique');

    const mine = await withScripts(visitor, me);
    await mine.page.goto(slotsPath(id, { date: b.date, staff_id: b.staffId }));
    expect(await texts(mine.page, 'service-name')).toEqual([norm(name)]);
    await expectNoInjection(mine.page, 'la page des créneaux');
    await mine.page.goto(bookPath(id, b.staffId, b.at(15)));
    await expectNoInjection(mine.page, 'la page de réservation');
    await mine.page.goto('/bookings');
    expect(await texts(mine.page, 'booking-service')).toEqual([norm(name)]);
    await expectNoInjection(mine.page, '/bookings');
    await mine.page.goto(`/bookings/${booking.id}`);
    expect(await texts(mine.page, 'booking-service')).toEqual([norm(name)]);
    await expectNoInjection(mine.page, 'la page de la réservation');

    const theirs = await withScripts(visitor, a);
    await theirs.page.goto('/admin/services');
    await expect(tid(theirs.page.locator(`[data-testid="service-row"][data-service-id="${id}"]`), 'service-name')).toHaveText(norm(name));
    await expectNoInjection(theirs.page, '/admin/services');
    await theirs.page.goto(`/admin/services/${id}`);
    await expect(tid(theirs.page, 'edit-service-name')).toHaveValue(name);
    await expectNoInjection(theirs.page, 'la page de modification');
    expect([...mine.dialogs, ...theirs.dialogs]).toEqual([]);
  });

  test(`S1 terme de recherche contenant ${KIND[i]} : rien n'est injecté`, async ({ staff, visitor }) => {
    const s = await withScripts(visitor, await staff());
    await s.page.goto(`/staff/bookings?${new URLSearchParams({ q: payload })}`);
    await expectNoInjection(s.page, '/staff/bookings?q=');
    await s.page.goto(`/staff/bookings?${new URLSearchParams({ q: payload, status: payload, cursor: payload })}`);
    await expectNoInjection(s.page, '/staff/bookings, tous paramètres');
    expect(s.dialogs).toEqual([]);
  });
}

// Un nom de fichier ne porte ni « / » ni guillemet : le navigateur les transformerait avant l'envoi.
for (const [what, filename] of [
  ['<img onerror=...>', '<img src=x onerror=window.__xss=1>.pdf'],
  ['<svg onload=...>', '<svg onload=window.__xss=1>.pdf'],
] as const) {
  test(`S1 nom de fichier contenant ${what} affiché comme texte`, async ({ client, staff, visitor, slots }) => {
    const me = await client();
    const b = slots.block(15);
    const booking = await (await me.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
    await attach(me.page, booking.id, file('pdf', filename));
    expect((await bookingPage(me.page, booking.id)).attachments.map((x) => x.name)).toEqual([filename]);

    for (const who of [me, await staff()]) {
      const view = await withScripts(visitor, who);
      await view.page.goto(`/bookings/${booking.id}`);
      expect(await texts(view.page, 'attachment-name')).toEqual([filename]);
      expect(await view.page.evaluate(() => document.querySelectorAll('svg[onload], img[onerror]').length)).toBe(0);
      await expectNoInjection(view.page, 'la page de la réservation');
      expect(view.dialogs).toEqual([]);
    }
  });
}

test('S1 code de remise et paramètres renvoyés dans une page d\'erreur : rien n\'est injecté', async ({ client, visitor, slots, data }) => {
  const me = await client();
  const b = slots.block(15);
  const view = await withScripts(visitor, me);
  for (const payload of PAYLOADS) {
    await view.page.goto(bookPath(SVC.diagnostic, b.staffId, b.at()));
    await setField(tid(view.page, 'book-code'), payload);
    await submit(view.page, tid(view.page, 'book-submit'));
    await expectNoInjection(view.page, 'la réservation refusée');
    await view.page.goto(`/services/${SVC.diagnostic}/slots?${new URLSearchParams({ date: payload, staff_id: payload })}`);
    await expectNoInjection(view.page, 'la page des créneaux');
    await view.page.goto(`/services/${SVC.diagnostic}/book?${new URLSearchParams({ staff_id: String(data.staff[0].id), start: payload })}`);
    await expectNoInjection(view.page, 'la page de réservation');
  }
  expect(view.dialogs).toEqual([]);
  expect((await (await me.api()).allBookings()).flat(), 'rien n\'est créé').toEqual([]);
});

test('S1 fichier refusé au nom piégé : rien n\'est injecté dans la page d\'erreur', async ({ client, visitor, slots }) => {
  const me = await client();
  const b = slots.block(15);
  const booking = await (await me.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  const view = await withScripts(visitor, me);
  await submitAttachment(view.page, booking.id, { name: '<img src=x onerror=window.__xss=1>.txt', mimeType: 'text/plain', buffer: Buffer.from('bonjour') });
  await expectNoInjection(view.page, 'le refus du fichier');
  expect(view.dialogs).toEqual([]);
});
