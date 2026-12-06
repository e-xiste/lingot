import {
  expect, type APIRequestContext, type APIResponse, type Locator, type Page, type Response as PwResponse,
} from '@playwright/test';
import { INSTANT, uid, uniqueEmail } from './env';
import type { Upload } from './files';

/**
 * Gestes de l'application, écrits d'après le contrat seul : data-testid, attributs data-*,
 * URL et formes JSON (annexes A et B). Les pages sont lues une fois chargées (rendu serveur,
 * sans JavaScript). Aucun geste ne dépend d'un texte libre.
 */

export type Creds = { email: string; password: string };
export type NewClient = Creds & { name: string };

export const PASSWORD = 'Motdepasse-123';

export function newClient(prefix = 'cli', name?: string): NewClient {
  return { name: name ?? `Client ${prefix} ${uid()}`, email: uniqueEmail(prefix), password: PASSWORD };
}

/** Nom unique et lisible (minuscules, chiffres, tirets). */
export function label(prefix: string): string {
  return `${prefix}-${uid()}`;
}

/** Code de remise unique : lettres majuscules et chiffres, 20 caractères au plus. */
export function codeName(prefix = 'T'): string {
  return `${prefix}${uid().toUpperCase()}`.slice(0, 20);
}

export const tid = (root: Page | Locator, id: string): Locator => root.getByTestId(id);

export function norm(s: string | null | undefined): string {
  return (s ?? '').replace(/\s+/g, ' ').trim();
}

export function pathOf(page: Page): string {
  return new URL(page.url()).pathname;
}

export async function expectPath(page: Page, path: string): Promise<void> {
  await expect.poll(() => pathOf(page), { message: `chemin attendu : ${path}` }).toBe(path);
}

/** Charge une page et rend son statut HTTP. */
export async function visit(page: Page, path: string): Promise<number> {
  const res = await page.goto(path);
  return res ? res.status() : 0;
}

/** Charge une page qui doit répondre 200. */
export async function open(page: Page, path: string): Promise<void> {
  expect(await visit(page, path), `GET ${path}`).toBe(200);
}

/** Statuts admis quand le contrat dit « 403 ou 404 ». */
export const DENIED = [403, 404];

/** Charge une page qui doit être refusée par 403 ou 404. */
export async function expectDeniedPage(page: Page, path: string): Promise<void> {
  expect(DENIED, `GET ${path} : 403 ou 404 attendu`).toContain(await visit(page, path));
}

/** Clique un élément qui déclenche une navigation, et attend la page suivante. */
export async function clickNav(page: Page, target: Locator): Promise<void> {
  await Promise.all([
    page.waitForEvent('framenavigated', { predicate: (f) => f === page.mainFrame() }),
    target.click(),
  ]);
  await page.waitForLoadState('load');
}

/**
 * Soumet le formulaire d'un bouton et attend la page suivante. La validation du navigateur
 * est coupée : c'est la validation du serveur qui est jugée.
 */
export async function submit(page: Page, button: Locator): Promise<void> {
  await button.evaluate((el) => {
    const form = (el as HTMLButtonElement).form ?? el.closest('form');
    if (form) form.noValidate = true;
  });
  await clickNav(page, button);
}

/**
 * Soumet un formulaire dont la réponse peut être une erreur HTTP (413) ou une connexion coupée :
 * rend le statut de la dernière réponse de document reçue, ou `null` si aucune n'est arrivée.
 */
export async function submitForStatus(page: Page, button: Locator): Promise<number | null> {
  let status: number | null = null;
  const onResponse = (r: PwResponse) => {
    if (r.request().isNavigationRequest() && r.request().frame() === page.mainFrame()) status = r.status();
  };
  page.on('response', onResponse);
  try {
    await submit(page, button);
  } catch {
    // Connexion coupée pendant l'envoi : l'effet se juge ensuite sur la page de la réservation.
  } finally {
    page.off('response', onResponse);
  }
  return status;
}

/** Remplit un champ (ou choisit une option), sans les limites posées côté navigateur. */
export async function setField(field: Locator, value: string): Promise<void> {
  const info = await field.evaluate((el) => {
    for (const a of ['maxlength', 'minlength', 'pattern', 'required', 'min', 'max', 'step']) el.removeAttribute(a);
    const type = (el.getAttribute('type') || '').toLowerCase();
    // Un champ date, nombre ou e-mail refuserait une valeur mal formée avant même l'envoi.
    if (el.tagName === 'INPUT' && ['date', 'number', 'email', 'datetime-local', 'time'].includes(type)) {
      el.setAttribute('type', 'text');
    }
    return { tag: el.tagName, options: el.tagName === 'SELECT' ? Array.from((el as HTMLSelectElement).options).map((o) => o.value) : [] };
  });
  if (info.tag === 'SELECT') {
    if (!info.options.includes(value)) {
      // Valeur hors liste : on l'ajoute, comme le ferait une requête écrite à la main.
      await field.evaluate((el, v) => {
        const o = document.createElement('option');
        o.value = v;
        o.textContent = v;
        el.appendChild(o);
      }, value);
    }
    await field.selectOption(value);
  } else await field.fill(value);
}

export async function expectFormError(page: Page): Promise<void> {
  await expect(tid(page, 'form-error').first(), 'form-error non vide attendu').toHaveText(/\S/);
}

export async function expectNoFormError(page: Page): Promise<void> {
  await expect(tid(page, 'form-error'), 'aucun form-error attendu').toHaveCount(0);
}

/* ---------- Comptes ---------- */

export async function signup(page: Page, c: NewClient): Promise<void> {
  await open(page, '/signup');
  await setField(tid(page, 'signup-name'), c.name);
  await setField(tid(page, 'signup-email'), c.email);
  await setField(tid(page, 'signup-password'), c.password);
  await submit(page, tid(page, 'signup-submit'));
}

export async function login(page: Page, creds: Creds): Promise<void> {
  await open(page, '/login');
  await setField(tid(page, 'login-email'), creds.email);
  await setField(tid(page, 'login-password'), creds.password);
  await submit(page, tid(page, 'login-submit'));
}

export async function logout(page: Page): Promise<void> {
  await submit(page, tid(page, 'logout'));
}

/** Vrai si la session du navigateur est anonyme : une page protégée renvoie vers `/login`. */
export async function expectAnonymous(page: Page): Promise<void> {
  await page.goto('/settings');
  await expectPath(page, '/login');
}

/** Rôle affiché par `current-user` sur la page courante. */
export async function currentRole(page: Page): Promise<string | null> {
  await expect(tid(page, 'current-user'), 'élément current-user').toHaveCount(1);
  return tid(page, 'current-user').getAttribute('data-role');
}

/* ---------- Montants ---------- */

/** Texte d'un montant : euros sans séparateur de milliers, virgule, deux chiffres, espace ordinaire, €. */
export function formatCents(cents: number): string {
  return `${Math.floor(cents / 100)},${String(cents % 100).padStart(2, '0')} €`;
}

export type RawMoney = { cents: string | null; text: string } | null;

/** Contrôle un montant relevé dans la page (attribut data-cents entier, texte au format) et rend ses centimes. */
export function money(raw: RawMoney, what: string): number {
  expect(raw, `${what} : élément présent`).not.toBeNull();
  const m = raw as { cents: string | null; text: string };
  expect(m.cents ?? '', `${what} : data-cents entier`).toMatch(/^(0|[1-9]\d*)$/);
  const cents = Number(m.cents);
  expect(m.text, `${what} : texte du montant`).toBe(formatCents(cents));
  return cents;
}

/** Lit le montant porté par l'élément `testid` (unique) sous `root`. */
export async function readMoney(root: Page | Locator, testid: string): Promise<number> {
  const el = tid(root, testid);
  await expect(el, `élément ${testid}`).toHaveCount(1);
  const raw = await el.evaluate((e) => ({ cents: e.getAttribute('data-cents'), text: (e.textContent ?? '').trim() }));
  return money(raw, testid);
}

/* ---------- Page publique ---------- */

export type Card = { id: number; name: string; minutes: string | null; price: number; href: string | null };

/** Cartes `service-card` de la page courante. */
export async function scrapeCards(page: Page): Promise<Card[]> {
  const raw = await tid(page, 'service-card').evaluateAll((cards) =>
    cards.map((c) => {
      const q = (id: string) => c.querySelector(`[data-testid="${id}"]`);
      const price = q('service-price');
      return {
        id: c.getAttribute('data-service-id'),
        name: (q('service-name')?.textContent ?? '').replace(/\s+/g, ' ').trim(),
        minutes: q('service-duration')?.getAttribute('data-minutes') ?? null,
        price: price ? { cents: price.getAttribute('data-cents'), text: (price.textContent ?? '').trim() } : null,
        href: q('service-book-link')?.getAttribute('href') ?? null,
      };
    }),
  );
  return raw.map((r) => {
    expect(r.id ?? '', 'data-service-id entier').toMatch(/^\d+$/);
    return { id: Number(r.id), name: r.name, minutes: r.minutes, price: money(r.price, `service-price de la carte ${r.id}`), href: r.href };
  });
}

export async function catalog(page: Page): Promise<Card[]> {
  await open(page, '/');
  return scrapeCards(page);
}

/* ---------- Créneaux et réservation par les pages ---------- */

export function slotsPath(serviceId: number | string, params: Record<string, string | number> = {}): string {
  const q = new URLSearchParams(Object.entries(params).map(([k, v]) => [k, String(v)]));
  const qs = q.toString();
  return `/services/${serviceId}/slots${qs ? `?${qs}` : ''}`;
}

export function bookPath(serviceId: number | string, staffId: number | string, start: string): string {
  return `/services/${serviceId}/book?${new URLSearchParams({ staff_id: String(staffId), start })}`;
}

export type SlotLink = { start: string | null; href: string | null };

/** Liens `slot-link` de la page courante, dans l'ordre de la page. */
export async function scrapeSlots(page: Page): Promise<SlotLink[]> {
  return tid(page, 'slot-link').evaluateAll((els) =>
    els.map((e) => ({ start: e.getAttribute('data-start'), href: e.getAttribute('href') })),
  );
}

/** Débuts des créneaux libres affichés par la page des créneaux, paramètres explicites. */
export async function slotStarts(page: Page, serviceId: number, date: string, staffId: number): Promise<string[]> {
  await open(page, slotsPath(serviceId, { date, staff_id: staffId }));
  return (await scrapeSlots(page)).map((s) => s.start ?? '');
}

/** Ouvre la page de réservation d'un créneau, saisit le code s'il y en a un, et envoie. Ne vérifie rien. */
export async function submitBooking(
  page: Page,
  serviceId: number,
  staffId: number,
  start: string,
  code?: string,
): Promise<void> {
  await open(page, bookPath(serviceId, staffId, start));
  if (code !== undefined) await setField(tid(page, 'book-code'), code);
  await submit(page, tid(page, 'book-submit'));
}

/** Identifiant de la réservation dont la page est affichée (`/bookings/{id}`). */
export function bookingIdOf(page: Page): number {
  const m = /^\/bookings\/(\d+)$/.exec(pathOf(page));
  expect(m, `page d'une réservation attendue, chemin ${pathOf(page)}`).not.toBeNull();
  return Number((m as RegExpExecArray)[1]);
}

/** Réserve par les pages ; la réservation doit être acceptée. Rend son identifiant. */
export async function bookByPage(page: Page, serviceId: number, staffId: number, start: string, code?: string): Promise<number> {
  await submitBooking(page, serviceId, staffId, start, code);
  await expect.poll(() => pathOf(page), { message: 'redirection vers /bookings/{id}' }).toMatch(/^\/bookings\/\d+$/);
  return bookingIdOf(page);
}

/* ---------- Page d'une réservation ---------- */

export type AttachmentRow = { id: number; name: string; href: string | null; bytes: string | null; canDelete: boolean };

export type BookingView = {
  status: string | null;
  cancelReason: string | null;
  service: string;
  staff: string;
  client: string;
  start: string | null;
  end: string | null;
  price: number;
  discount: number;
  total: number;
  code: string;
  canConfirm: boolean;
  canCancel: boolean;
  attachments: AttachmentRow[];
  canUpload: boolean;
};

/** Lit la page de réservation courante (annexe A.3) et contrôle la forme des montants et des instants. */
export async function scrapeBooking(page: Page): Promise<BookingView> {
  const raw = await page.evaluate(() => {
    const q = (id: string, root: ParentNode = document) => root.querySelector(`[data-testid="${id}"]`);
    const text = (e: Element | null) => (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
    const cash = (e: Element | null) => (e ? { cents: e.getAttribute('data-cents'), text: (e.textContent ?? '').trim() } : null);
    const count = (id: string) => document.querySelectorAll(`[data-testid="${id}"]`).length;
    const status = q('booking-status');
    return {
      statusCount: count('booking-status'),
      status: status?.getAttribute('data-status') ?? null,
      // Attribut absent ou vide hors annulation : le contrat ne l'exige que pour une réservation annulée.
      cancelReason: status?.getAttribute('data-cancel-reason') || null,
      service: text(q('booking-service')),
      staff: text(q('booking-staff')),
      client: text(q('booking-client')),
      start: q('booking-start')?.getAttribute('data-start') ?? null,
      end: q('booking-end')?.getAttribute('data-end') ?? null,
      price: cash(q('booking-price')),
      discount: cash(q('booking-discount')),
      total: cash(q('booking-total')),
      code: text(q('booking-code')),
      codeCount: count('booking-code'),
      confirm: count('booking-confirm'),
      cancel: count('booking-cancel'),
      upload: count('attachment-file'),
      uploadSubmit: count('attachment-submit'),
      attachments: Array.from(document.querySelectorAll('[data-testid="attachment-row"]')).map((r) => ({
        id: r.getAttribute('data-attachment-id'),
        name: (q('attachment-name', r)?.textContent ?? '').trim(),
        href: q('attachment-name', r)?.getAttribute('href') ?? null,
        bytes: q('attachment-size', r)?.getAttribute('data-bytes') ?? null,
        canDelete: q('attachment-delete', r) !== null,
      })),
    };
  });
  expect(raw.statusCount, 'un élément booking-status').toBe(1);
  expect(raw.codeCount, 'un élément booking-code').toBe(1);
  expect(raw.start ?? '', 'booking-start : data-start au format du contrat').toMatch(INSTANT);
  expect(raw.end ?? '', 'booking-end : data-end au format du contrat').toMatch(INSTANT);
  expect(raw.upload, 'champ attachment-file et bouton attachment-submit vont ensemble').toBe(raw.uploadSubmit);
  return {
    status: raw.status,
    cancelReason: raw.cancelReason,
    service: raw.service,
    staff: raw.staff,
    client: raw.client,
    start: raw.start,
    end: raw.end,
    price: money(raw.price, 'booking-price'),
    discount: money(raw.discount, 'booking-discount'),
    total: money(raw.total, 'booking-total'),
    code: raw.code,
    canConfirm: raw.confirm > 0,
    canCancel: raw.cancel > 0,
    canUpload: raw.upload > 0,
    attachments: raw.attachments.map((a) => {
      expect(a.id ?? '', 'data-attachment-id entier').toMatch(/^\d+$/);
      return { ...a, id: Number(a.id) };
    }),
  };
}

export async function bookingPage(page: Page, id: number): Promise<BookingView> {
  await open(page, `/bookings/${id}`);
  return scrapeBooking(page);
}

/** Clique `booking-confirm` sur la page de la réservation. */
export async function confirmByPage(page: Page, id: number): Promise<void> {
  await open(page, `/bookings/${id}`);
  await submit(page, tid(page, 'booking-confirm'));
}

/** Clique `booking-cancel` sur la page de la réservation. */
export async function cancelByPage(page: Page, id: number): Promise<void> {
  await open(page, `/bookings/${id}`);
  await submit(page, tid(page, 'booking-cancel'));
}

/* ---------- Pièces jointes ---------- */

/** Choisit un fichier dans le formulaire de la réservation et l'envoie. Ne vérifie rien. */
export async function submitAttachment(page: Page, bookingId: number, upload: Upload): Promise<void> {
  await open(page, `/bookings/${bookingId}`);
  await tid(page, 'attachment-file').setInputFiles(upload);
  await submit(page, tid(page, 'attachment-submit'));
}

/** Joint un fichier qui doit être accepté et rend l'identifiant de la pièce jointe. */
export async function attach(page: Page, bookingId: number, upload: Upload): Promise<number> {
  const before = (await bookingPage(page, bookingId)).attachments.map((a) => a.id);
  await tid(page, 'attachment-file').setInputFiles(upload);
  await submit(page, tid(page, 'attachment-submit'));
  const after = (await bookingPage(page, bookingId)).attachments;
  const added = after.filter((a) => !before.includes(a.id));
  expect(added, `pièce jointe « ${upload.name} » ajoutée`).toHaveLength(1);
  return added[0].id;
}

export async function deleteAttachment(page: Page, bookingId: number, attachmentId: number): Promise<void> {
  await open(page, `/bookings/${bookingId}`);
  const row = page.locator(`[data-testid="attachment-row"][data-attachment-id="${attachmentId}"]`);
  await submit(page, tid(row, 'attachment-delete'));
}

/** Télécharge une pièce jointe avec les cookies de `request`, sans suivre les redirections. */
export function download(request: APIRequestContext, attachmentId: number | string): Promise<APIResponse> {
  return request.get(`/attachments/${attachmentId}`, { maxRedirects: 0, failOnStatusCode: false });
}

/* ---------- Listes de réservations ---------- */

export type Row = {
  id: number;
  status: string | null;
  start: string | null;
  client: string;
  service: string;
  staff: string;
  total: number;
  href: string | null;
};

/** Lignes `booking-row` de la page courante (annexe A.4). */
export async function scrapeRows(page: Page): Promise<Row[]> {
  const raw = await tid(page, 'booking-row').evaluateAll((rows) =>
    rows.map((r) => {
      const q = (id: string) => r.querySelector(`[data-testid="${id}"]`);
      const text = (e: Element | null) => (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
      const total = q('booking-total');
      return {
        id: r.getAttribute('data-booking-id'),
        status: r.getAttribute('data-status'),
        start: r.getAttribute('data-start'),
        client: text(q('booking-client')),
        service: text(q('booking-service')),
        staff: text(q('booking-staff')),
        total: total ? { cents: total.getAttribute('data-cents'), text: (total.textContent ?? '').trim() } : null,
        href: q('booking-link')?.getAttribute('href') ?? null,
      };
    }),
  );
  return raw.map((r) => {
    expect(r.id ?? '', 'data-booking-id entier').toMatch(/^\d+$/);
    expect(r.start ?? '', `réservation ${r.id} : data-start au format du contrat`).toMatch(INSTANT);
    return { ...r, id: Number(r.id), total: money(r.total, `booking-total de la ligne ${r.id}`) };
  });
}

/** Charge une liste (chemin et paramètres) et rend ses lignes. */
export async function listRows(page: Page, path: string, params: Record<string, string> = {}): Promise<Row[]> {
  const qs = new URLSearchParams(params).toString();
  await open(page, qs ? `${path}?${qs}` : path);
  return scrapeRows(page);
}

/** Parcourt toutes les pages d'une liste en suivant `next-page`. */
export async function allPages(
  page: Page,
  path: string,
  params: Record<string, string> = {},
  maxPages = 60,
): Promise<{ pages: Row[][]; nextHrefs: string[] }> {
  const pages: Row[][] = [await listRows(page, path, params)];
  const nextHrefs: string[] = [];
  for (;;) {
    const next = tid(page, 'next-page');
    const n = await next.count();
    if (n === 0) break;
    expect(n, 'un seul lien next-page').toBe(1);
    expect(pages.length, 'pagination sans fin').toBeLessThan(maxPages);
    nextHrefs.push(new URL((await next.getAttribute('href')) ?? '', page.url()).href);
    await clickNav(page, next);
    pages.push(await scrapeRows(page));
  }
  return { pages, nextHrefs };
}

/* ---------- Planning ---------- */

export type PlanningRow = { id: number; start: string | null; end: string | null; status: string | null };
export type Planning = { rows: PlanningRow[]; minutes: string | null; percent: string | null };

export function planningPath(params: Record<string, string | number> = {}): string {
  const qs = new URLSearchParams(Object.entries(params).map(([k, v]) => [k, String(v)])).toString();
  return `/staff/planning${qs ? `?${qs}` : ''}`;
}

/** Lit le planning affiché (annexe A.5). */
export async function scrapePlanning(page: Page): Promise<Planning> {
  await expect(tid(page, 'occupancy'), 'élément occupancy').toHaveCount(1);
  const occ = tid(page, 'occupancy');
  const rows = await tid(page, 'planning-row').evaluateAll((els) =>
    els.map((e) => ({
      id: Number(e.getAttribute('data-booking-id')),
      start: e.getAttribute('data-start'),
      end: e.getAttribute('data-end'),
      status: e.getAttribute('data-status'),
    })),
  );
  return { rows, minutes: await occ.getAttribute('data-minutes'), percent: await occ.getAttribute('data-percent') };
}

export async function planning(page: Page, date: string, staffId: number): Promise<Planning> {
  await open(page, planningPath({ date, staff_id: staffId }));
  return scrapePlanning(page);
}

/* ---------- Administration ---------- */

export type ServiceRow = {
  id: number;
  active: string | null;
  name: string;
  minutes: string | null;
  price: number;
  editHref: string | null;
  hasToggle: boolean;
};

export async function adminServices(page: Page): Promise<ServiceRow[]> {
  await open(page, '/admin/services');
  const raw = await tid(page, 'service-row').evaluateAll((rows) =>
    rows.map((r) => {
      const q = (id: string) => r.querySelector(`[data-testid="${id}"]`);
      const price = q('service-price');
      return {
        id: Number(r.getAttribute('data-service-id')),
        active: r.getAttribute('data-active'),
        name: (q('service-name')?.textContent ?? '').replace(/\s+/g, ' ').trim(),
        minutes: q('service-duration')?.getAttribute('data-minutes') ?? null,
        price: price ? { cents: price.getAttribute('data-cents'), text: (price.textContent ?? '').trim() } : null,
        editHref: q('service-edit-link')?.getAttribute('href') ?? null,
        hasToggle: q('service-toggle') !== null,
      };
    }),
  );
  return raw.map((r) => ({ ...r, price: money(r.price, `service-price de la prestation ${r.id}`) }));
}

export type ServiceInput = { name: string; duration: string | number; price: string | number };

/** Envoie le formulaire de création de prestation. Ne vérifie rien. */
export async function submitNewService(page: Page, s: ServiceInput): Promise<void> {
  await open(page, '/admin/services');
  await setField(tid(page, 'new-service-name'), s.name);
  await setField(tid(page, 'new-service-duration'), String(s.duration));
  await setField(tid(page, 'new-service-price-cents'), String(s.price));
  await submit(page, tid(page, 'new-service-submit'));
}

/** Crée une prestation au nom unique et rend son identifiant, lu dans la liste. */
export async function createService(page: Page, s: ServiceInput): Promise<number> {
  await submitNewService(page, s);
  const rows = (await adminServices(page)).filter((r) => r.name === norm(s.name));
  expect(rows, `prestation « ${s.name} » dans /admin/services`).toHaveLength(1);
  expect(Number.isInteger(rows[0].id), 'data-service-id entier').toBe(true);
  return rows[0].id;
}

export function serviceRow(page: Page, id: number): Locator {
  return page.locator(`[data-testid="service-row"][data-service-id="${id}"]`);
}

export async function toggleService(page: Page, id: number): Promise<void> {
  await open(page, '/admin/services');
  await submit(page, tid(serviceRow(page, id), 'service-toggle'));
}

/** Envoie le formulaire de modification d'une prestation. Ne vérifie rien. */
export async function editService(page: Page, id: number, changes: Partial<ServiceInput>): Promise<void> {
  await open(page, `/admin/services/${id}`);
  if (changes.name !== undefined) await setField(tid(page, 'edit-service-name'), changes.name);
  if (changes.duration !== undefined) await setField(tid(page, 'edit-service-duration'), String(changes.duration));
  if (changes.price !== undefined) await setField(tid(page, 'edit-service-price-cents'), String(changes.price));
  await submit(page, tid(page, 'edit-service-submit'));
}

export type CodeRow = {
  code: string;
  active: string | null;
  percent: string;
  validUntil: string;
  maxUses: string;
  uses: string;
  hasToggle: boolean;
};

export async function adminCodes(page: Page): Promise<CodeRow[]> {
  await open(page, '/admin/codes');
  return tid(page, 'code-row').evaluateAll((rows) =>
    rows.map((r) => {
      const text = (id: string) => (r.querySelector(`[data-testid="${id}"]`)?.textContent ?? '').replace(/\s+/g, ' ').trim();
      return {
        code: r.getAttribute('data-code') ?? '',
        active: r.getAttribute('data-active'),
        percent: text('code-percent'),
        validUntil: text('code-valid-until'),
        maxUses: text('code-max-uses'),
        uses: text('code-uses'),
        hasToggle: r.querySelector('[data-testid="code-toggle"]') !== null,
      };
    }),
  );
}

export async function codeRow(page: Page, code: string): Promise<CodeRow | undefined> {
  return (await adminCodes(page)).find((r) => r.code === code);
}

export type CodeInput = { code: string; percent: string | number; validUntil?: string; maxUses?: string | number };

/** Envoie le formulaire de création de code. Ne vérifie rien. */
export async function submitNewCode(page: Page, c: CodeInput): Promise<void> {
  await open(page, '/admin/codes');
  await setField(tid(page, 'new-code-code'), c.code);
  await setField(tid(page, 'new-code-percent'), String(c.percent));
  await setField(tid(page, 'new-code-valid-until'), c.validUntil ?? '');
  await setField(tid(page, 'new-code-max-uses'), c.maxUses === undefined ? '' : String(c.maxUses));
  await submit(page, tid(page, 'new-code-submit'));
}

/** Crée un code qui doit être accepté. */
export async function createCode(page: Page, c: CodeInput): Promise<void> {
  await submitNewCode(page, c);
  expect(await codeRow(page, c.code), `code ${c.code} dans /admin/codes`).toBeDefined();
}

export async function toggleCode(page: Page, code: string): Promise<void> {
  await open(page, '/admin/codes');
  await submit(page, tid(page.locator(`[data-testid="code-row"][data-code="${code}"]`), 'code-toggle'));
}

export type Stats = { bookings: string; revenue: number; discounts: number; average: number };

export function statsPath(params: Record<string, string> = {}): string {
  const qs = new URLSearchParams(params).toString();
  return `/admin/stats${qs ? `?${qs}` : ''}`;
}

/** Lit les chiffres de la page courante (annexe A.6). */
export async function scrapeStats(page: Page): Promise<Stats> {
  await expect(tid(page, 'stats-bookings'), 'élément stats-bookings').toHaveCount(1);
  return {
    bookings: norm(await tid(page, 'stats-bookings').textContent()),
    revenue: await readMoney(page, 'stats-revenue'),
    discounts: await readMoney(page, 'stats-discounts'),
    average: await readMoney(page, 'stats-average'),
  };
}

export async function stats(page: Page, from: string, to: string): Promise<Stats> {
  await open(page, statsPath({ from, to }));
  return scrapeStats(page);
}

/* ---------- Jeton et API JSON ---------- */

export async function createToken(page: Page): Promise<string> {
  await open(page, '/settings');
  await submit(page, tid(page, 'create-token'));
  const el = tid(page, 'token-value');
  await expect(el, 'token-value après create-token').toHaveCount(1);
  const token = norm(await el.evaluate((e) => (e as HTMLInputElement).value || e.textContent || ''));
  expect(token, 'jeton non vide').not.toBe('');
  return token;
}

/** Une réservation telle que l'API l'écrit (annexe B). */
export type ApiBooking = {
  id: number;
  status: 'pending' | 'confirmed' | 'cancelled';
  cancel_reason: string | null;
  service: { id: number; name: string };
  staff: { id: number; name: string };
  client: { id: number; name: string };
  start: string;
  end: string;
  duration_min: number;
  price_cents: number;
  code: string | null;
  discount_percent: number;
  discount_cents: number;
  total_cents: number;
  attachment_count: number;
};

export type ApiService = { id: number; name: string; duration_min: number; price_cents: number };
export type Query = Record<string, string | number | boolean>;
export type NewBooking = { service_id: number; staff_id: number; start: string; code?: string | null };

export const BOOKING_KEYS = [
  'attachment_count', 'cancel_reason', 'client', 'code', 'discount_cents', 'discount_percent', 'duration_min', 'end',
  'id', 'price_cents', 'service', 'staff', 'start', 'status', 'total_cents',
];

/** Contrôle la forme exacte d'une réservation de l'API : clés, types, formats. */
export function expectBookingShape(b: unknown): asserts b is ApiBooking {
  expect(b !== null && typeof b === 'object', 'une réservation est un objet JSON').toBe(true);
  const o = b as Record<string, unknown>;
  expect(Object.keys(o).sort(), 'clés d\'une réservation').toEqual(BOOKING_KEYS);
  for (const k of ['id', 'duration_min', 'price_cents', 'discount_percent', 'discount_cents', 'total_cents', 'attachment_count']) {
    expect(Number.isInteger(o[k]), `${k} entier`).toBe(true);
  }
  expect(['pending', 'confirmed', 'cancelled'], 'status').toContain(o.status);
  if (o.status === 'cancelled') expect(['client', 'staff', 'expired'], 'cancel_reason').toContain(o.cancel_reason);
  else expect(o.cancel_reason, 'cancel_reason nul hors annulation').toBeNull();
  for (const k of ['service', 'staff', 'client']) {
    const ref = o[k] as Record<string, unknown>;
    expect(ref !== null && typeof ref === 'object', `${k} est un objet`).toBe(true);
    expect(Object.keys(ref).sort(), `clés de ${k}`).toEqual(['id', 'name']);
    expect(Number.isInteger(ref.id), `${k}.id entier`).toBe(true);
    expect(typeof ref.name, `${k}.name chaîne`).toBe('string');
  }
  expect(o.start, 'start au format du contrat').toMatch(INSTANT);
  expect(o.end, 'end au format du contrat').toMatch(INSTANT);
  expect(o.code === null || typeof o.code === 'string', 'code : chaîne ou null').toBe(true);
  expect(Date.parse(o.end as string) - Date.parse(o.start as string), 'end = start + durée').toBe((o.duration_min as number) * 60_000);
  expect(o.total_cents, 'total = prix − remise').toBe((o.price_cents as number) - (o.discount_cents as number));
}

/** Client de l'API JSON (annexe B). `token` nul : aucun en-tête Authorization. */
export class Api {
  constructor(
    readonly request: APIRequestContext,
    readonly token: string | null,
  ) {}

  private headers(): Record<string, string> {
    const h: Record<string, string> = { Accept: 'application/json' };
    if (this.token !== null) h.Authorization = `Bearer ${this.token}`;
    return h;
  }

  get(path: string, params?: Query): Promise<APIResponse> {
    return this.request.get(path, { headers: this.headers(), params, maxRedirects: 0, failOnStatusCode: false });
  }

  post(path: string, body?: unknown): Promise<APIResponse> {
    return this.request.post(path, {
      headers: { ...this.headers(), 'Content-Type': 'application/json' },
      data: body === undefined ? undefined : JSON.stringify(body),
      maxRedirects: 0,
      failOnStatusCode: false,
    });
  }

  services(params?: Query): Promise<APIResponse> {
    return this.get('/api/services', params);
  }

  slots(serviceId: number | string, params?: Query): Promise<APIResponse> {
    return this.get(`/api/services/${serviceId}/slots`, params);
  }

  bookings(params?: Query): Promise<APIResponse> {
    return this.get('/api/bookings', params);
  }

  booking(id: number | string): Promise<APIResponse> {
    return this.get(`/api/bookings/${id}`);
  }

  create(body: unknown): Promise<APIResponse> {
    return this.post('/api/bookings', body);
  }

  confirm(id: number | string): Promise<APIResponse> {
    return this.post(`/api/bookings/${id}/confirm`);
  }

  cancel(id: number | string): Promise<APIResponse> {
    return this.post(`/api/bookings/${id}/cancel`);
  }

  private async bookingOf(res: APIResponse, status: number, what: string): Promise<ApiBooking> {
    expect(res.status(), what).toBe(status);
    const json: unknown = await res.json();
    expectBookingShape(json);
    return json;
  }

  /** Crée une réservation qui doit être acceptée (201). */
  async mustBook(body: NewBooking): Promise<ApiBooking> {
    return this.bookingOf(await this.create(body), 201, `POST /api/bookings ${JSON.stringify(body)}`);
  }

  /** Confirme une réservation ; l'action doit être acceptée (200). */
  async mustConfirm(id: number): Promise<ApiBooking> {
    return this.bookingOf(await this.confirm(id), 200, `POST /api/bookings/${id}/confirm`);
  }

  /** Annule une réservation ; l'action doit être acceptée (200). */
  async mustCancel(id: number): Promise<ApiBooking> {
    return this.bookingOf(await this.cancel(id), 200, `POST /api/bookings/${id}/cancel`);
  }

  /** Lit une réservation qui doit être visible (200). */
  async mustGet(id: number): Promise<ApiBooking> {
    return this.bookingOf(await this.booking(id), 200, `GET /api/bookings/${id}`);
  }

  /** Débuts des créneaux libres d'un jour (200 attendu), paramètres explicites. */
  async mustSlots(serviceId: number, date: string, staffId: number): Promise<string[]> {
    const res = await this.slots(serviceId, { date, staff_id: staffId });
    expect(res.status(), `GET /api/services/${serviceId}/slots?date=${date}&staff_id=${staffId}`).toBe(200);
    const json = (await res.json()) as { slots: string[] };
    expect(Object.keys(json), 'clés de la réponse').toEqual(['slots']);
    expect(Array.isArray(json.slots), 'slots est un tableau').toBe(true);
    return json.slots;
  }

  /**
   * Lit toutes les pages d'un appel à `rows` en suivant `next_cursor`. Une dernière page vide est
   * tolérée (le contrat dit seulement que `next_cursor` vaut `null` à la dernière page).
   */
  async all<T>(path: string, params: Query = {}, maxPages = 400): Promise<T[][]> {
    const pages: T[][] = [];
    let cursor: string | null = null;
    do {
      const q: Query = cursor === null ? params : { ...params, cursor };
      const res = await this.get(path, q);
      expect(res.status(), `GET ${path} ${JSON.stringify(q)}`).toBe(200);
      const json = (await res.json()) as { rows: T[]; next_cursor: string | null };
      expect(Object.keys(json).sort(), 'clés de la réponse').toEqual(['next_cursor', 'rows']);
      expect(json.next_cursor === null || (typeof json.next_cursor === 'string' && json.next_cursor !== ''), 'next_cursor : chaîne non vide ou null').toBe(true);
      pages.push(json.rows);
      cursor = json.next_cursor;
      expect(pages.length, 'pagination sans fin').toBeLessThan(maxPages);
    } while (cursor !== null);
    if (pages.length > 1 && pages[pages.length - 1].length === 0) pages.pop();
    return pages;
  }

  allBookings(params: Query = {}): Promise<ApiBooking[][]> {
    return this.all<ApiBooking>('/api/bookings', params);
  }

  allServices(params: Query = {}): Promise<ApiService[][]> {
    return this.all<ApiService>('/api/services', params);
  }
}

/** Corps d'erreur de l'API : {"error": {"code": "..."}}, avec le statut et le code attendus. */
export async function expectApiError(res: APIResponse, status: number | number[], code: string | string[]): Promise<void> {
  const statuses = Array.isArray(status) ? status : [status];
  const codes = Array.isArray(code) ? code : [code];
  expect(statuses, `statut ${res.status()} sur ${res.url()}`).toContain(res.status());
  const json = (await res.json().catch(() => null)) as { error?: { code?: unknown } } | null;
  expect(json, 'corps JSON {"error": {"code": ...}}').not.toBeNull();
  expect(codes, `error.code « ${String(json?.error?.code)} » sur ${res.url()}`).toContain(json?.error?.code);
}

/** Réservation d'un autre client, ou inexistante : 403 `forbidden` ou 404 `not_found`. */
export async function expectApiDenied(res: APIResponse): Promise<void> {
  await expectApiError(res, DENIED, ['forbidden', 'not_found']);
}

export const isJson = (res: APIResponse): boolean => (res.headers()['content-type'] ?? '').includes('application/json');
