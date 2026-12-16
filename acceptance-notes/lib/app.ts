import { expect, type APIRequestContext, type APIResponse, type Frame, type Locator, type Page, type Response as PwResponse } from '@playwright/test';
import { sleep, uid } from './env';
import type { FilePart } from './forms';

/**
 * Gestes de l'application, écrits d'après le contrat seul : data-testid, attributs data-* et URL
 * (annexe A). Aucun geste ne dépend d'un texte libre ni du balisage.
 */
export type Creds = { email: string; password: string };
export type Account = Creds & { name: string };

export const PASSWORD = 'Motdepasse-123';

export function newAccount(over: Partial<Account> = {}): Account {
  const u = uid();
  return { email: `z${u}@example.test`, password: PASSWORD, name: `Compte ${u}`, ...over };
}

export const tid = (root: Page | Locator, id: string): Locator => root.getByTestId(id);
export const pathOf = (page: Page): string => new URL(page.url()).pathname;

export async function expectPath(page: Page, path: string): Promise<void> {
  await expect.poll(() => pathOf(page), { message: `chemin attendu : ${path}` }).toBe(path);
}

/** Charge une page et rend son statut HTTP. Un refus au corps vide, que Chrome traite en erreur, est admis. */
export async function visit(page: Page, path: string): Promise<number> {
  let status = 0;
  const onResponse = (r: PwResponse) => {
    if (r.request().isNavigationRequest() && r.request().frame() === page.mainFrame()) status = r.status();
  };
  let errorShown = () => {};
  const errorPage = new Promise<void>((r) => (errorShown = r));
  const onNavigated = (f: Frame) => {
    if (f === page.mainFrame() && f.url().startsWith('chrome-error:')) errorShown();
  };
  page.on('response', onResponse);
  page.on('framenavigated', onNavigated);
  try {
    const res = await page.goto(path);
    return res ? res.status() : status;
  } catch (e) {
    if (status >= 400 && String(e).includes('ERR_HTTP_RESPONSE_CODE_FAILURE')) {
      // Chrome charge alors sa propre page d'erreur : l'attendre, sinon elle interrompt la navigation suivante.
      await Promise.race([errorPage, sleep(2_000)]);
      return status;
    }
    throw e;
  } finally {
    page.off('response', onResponse);
    page.off('framenavigated', onNavigated);
  }
}

/** Charge une page qui doit répondre 200. */
export async function open(page: Page, path: string): Promise<void> {
  expect(await visit(page, path), `GET ${path}`).toBe(200);
}

/** Clique un élément qui déclenche une navigation, et attend la page suivante. */
export async function clickNav(page: Page, target: Locator): Promise<void> {
  await Promise.all([
    page.waitForEvent('framenavigated', { predicate: (f) => f === page.mainFrame() }),
    target.click(),
  ]);
  await page.waitForLoadState('load');
}

/** Soumet le formulaire d'un bouton. La validation du navigateur est coupée : celle du serveur est jugée. */
export async function submit(page: Page, button: Locator): Promise<void> {
  await button.evaluate((el) => {
    const form = (el as HTMLButtonElement).form ?? el.closest('form');
    if (form) form.noValidate = true;
  });
  await clickNav(page, button);
}

/**
 * Envoie le formulaire d'un bouton par une vraie navigation, dans une page où JavaScript est actif :
 * un script de la page qui intercepterait l'envoi n'est pas sollicité.
 */
export async function submitPlain(page: Page, button: Locator): Promise<void> {
  await Promise.all([
    page.waitForEvent('framenavigated', { predicate: (f) => f === page.mainFrame() }),
    button.evaluate((el) => {
      const b = el as HTMLButtonElement;
      const form = b.form ?? el.closest('form')!;
      if (b.name) form.insertAdjacentElement('beforeend', Object.assign(document.createElement('input'), { type: 'hidden', name: b.name, value: b.value }));
      HTMLFormElement.prototype.submit.call(form);
    }),
  ]);
  await page.waitForLoadState('load');
}

/** Remplit un champ, sans les limites posées côté navigateur. */
export async function setField(field: Locator, value: string): Promise<void> {
  await field.evaluate((el) => {
    for (const a of ['maxlength', 'minlength', 'pattern', 'required']) el.removeAttribute(a);
    // Un champ e-mail ou de recherche peut normaliser la valeur avant l'envoi.
    if (el.tagName === 'INPUT' && (el.getAttribute('type') || '').toLowerCase() === 'email') el.setAttribute('type', 'text');
  });
  await field.fill(value);
}

export async function expectFormError(page: Page): Promise<void> {
  await expect(tid(page, 'form-error').first(), 'un élément form-error non vide').toHaveText(/\S/);
}

/** Aucun message d'erreur affiché : élément absent, ou vide. */
export async function expectNoFormError(page: Page): Promise<void> {
  const text = (await tid(page, 'form-error').allTextContents()).join('').trim();
  expect(text, 'aucun form-error').toBe('');
}


/** Texte comparable : fins de ligne unifiées, espaces de mise en page du gabarit réduits, lignes vides retirées. */
export function norm(s: string): string {
  return s.replace(/\r\n?/g, '\n').split('\n').map((l) => l.replace(/[ \t ]+/g, ' ').trim()).filter((l) => l !== '').join('\n');
}

/** Identifiant final d'un chemin `/notes/12` ou `/notebooks/12`. */
export function idIn(page: Page, prefix: '/notes/' | '/notebooks/'): number {
  const p = pathOf(page);
  expect(p, `chemin ${prefix}{id} attendu`).toMatch(new RegExp(`^${prefix}\\d+$`));
  return Number(p.slice(prefix.length));
}

/* ---------- Comptes ---------- */

export async function fillSignup(page: Page, c: Account): Promise<void> {
  await setField(tid(page, 'signup-email'), c.email);
  await setField(tid(page, 'signup-password'), c.password);
  await setField(tid(page, 'signup-name'), c.name);
}

export async function trySignup(page: Page, c: Account): Promise<void> {
  await open(page, '/signup');
  await fillSignup(page, c);
  await submit(page, tid(page, 'signup-submit'));
}

export async function signup(page: Page, c: Account): Promise<void> {
  await trySignup(page, c);
  await expectPath(page, '/');
  await expectUser(page, c.email);
}

export async function tryLogin(page: Page, c: Creds): Promise<void> {
  await open(page, '/login');
  await setField(tid(page, 'login-email'), c.email);
  await setField(tid(page, 'login-password'), c.password);
  await submit(page, tid(page, 'login-submit'));
}

export async function login(page: Page, c: Creds): Promise<void> {
  await tryLogin(page, c);
  await expectPath(page, '/');
  await expectUser(page, c.email);
}

/** `current-user` porte l'adresse du compte, en minuscules. */
export async function expectUser(page: Page, email: string): Promise<void> {
  await expect(tid(page, 'current-user').first()).toHaveAttribute('data-email', email.toLowerCase());
}

/** Vrai si le navigateur de `page` a une session ouverte (la page `/` montre l'utilisateur courant). */
export async function hasSession(page: Page): Promise<boolean> {
  const status = await visit(page, '/');
  return status === 200 && (await tid(page, 'current-user').count()) > 0;
}

/** Page protégée demandée sans session : redirection vers /login, 401 ou 403. */
export async function expectClosed(page: Page, path: string): Promise<void> {
  const status = await visit(page, path);
  if ([401, 403].includes(status)) return;
  expect(pathOf(page), `GET ${path} sans session : /login, 401 ou 403 (statut ${status})`).toBe('/login');
}

/** Page d'un carnet dont on n'est pas membre, ou qui n'existe pas : 404 ou 403. */
export async function expectHidden(page: Page, path: string): Promise<void> {
  expect([403, 404], `GET ${path} : 404 ou 403`).toContain(await visit(page, path));
}

/** Réponse HTTP d'une action refusée à un anonyme : redirection vers /login, 401 ou 403. */
export function expectRefusedAnonymous(res: APIResponse, label: string): void {
  const s = res.status();
  if ([401, 403].includes(s)) return;
  expect([301, 302, 303, 307, 308], `${label} : redirection, 401 ou 403 (statut ${s})`).toContain(s);
  expect(new URL(res.headers()['location'] ?? '', res.url()).pathname, `${label} : redirection vers /login`).toBe('/login');
}

export async function createToken(page: Page): Promise<string> {
  await open(page, '/settings');
  await submit(page, tid(page, 'create-token'));
  const field = tid(page, 'token-value');
  await expect(field, 'le jeton est affiché après le clic').toHaveCount(1);
  const token = await field.evaluate((el) => ((el as HTMLInputElement).value || el.textContent || '').trim());
  expect(token, 'jeton non vide').not.toBe('');
  return token;
}

/* ---------- Lectures de pages ---------- */

export type NotebookRow = { id: number; role: string | null; name: string; href: string | null; count: number };

export const readNotebooks = (page: Page): Promise<NotebookRow[]> =>
  tid(page, 'notebook-row').evaluateAll((rows) =>
    rows.map((r) => {
      const link = r.querySelector('[data-testid="notebook-link"]') as HTMLAnchorElement | null;
      return {
        id: Number(r.getAttribute('data-notebook-id') ?? NaN),
        role: r.getAttribute('data-role'),
        name: (link?.textContent ?? '').trim(),
        href: link?.hasAttribute('href') ? new URL(link.href).pathname : null,
        count: Number(r.querySelector('[data-testid="note-count"]')?.getAttribute('data-count') ?? NaN),
      };
    }),
  );

export type NoteRow = { id: number; pinned: string | null; title: string; href: string | null; updatedAt: string | null; keywords: string[] };

/** Un titre ou un nom tel qu'affiché : blancs réduits à une espace. */
export const oneLine = (s: string) => norm(s).replace(/\n/g, ' ');

export const readNoteRows = async (root: Page | Locator): Promise<NoteRow[]> =>
  (await readNoteRowsRaw(root)).map((r) => ({ ...r, title: oneLine(r.title) }));

const readNoteRowsRaw = (root: Page | Locator): Promise<NoteRow[]> =>
  tid(root, 'note-row').evaluateAll((rows) =>
    rows.map((r) => {
      const link = r.querySelector('[data-testid="note-link"]') as HTMLAnchorElement | null;
      return {
        id: Number(r.getAttribute('data-note-id') ?? NaN),
        pinned: r.getAttribute('data-pinned'),
        title: (link?.textContent ?? '').trim(),
        href: link?.hasAttribute('href') ? new URL(link.href).pathname : null,
        updatedAt: r.querySelector('[data-testid="note-updated-at"]')?.getAttribute('data-updated-at') ?? null,
        keywords: Array.from(r.querySelectorAll('[data-testid="keyword"]')).map((k) => k.getAttribute('data-word') ?? ''),
      };
    }),
  );

export const rowIds = (rows: { id: number }[]) => rows.map((r) => r.id);

export type Attachment = { id: number; name: string; href: string | null; bytes: number; removable: boolean };
export type Detail = {
  id: number; title: string; body: string; version: number; updatedAt: string | null; author: string | null; pinned: string | null;
  remindOn: string | null; keywords: string[]; notebookHref: string | null; historyHref: string | null; attachments: Attachment[];
  buttons: string[];
};

/** Les boutons et champs réservés aux rôles qui écrivent, sur la page d'une note. */
export const WRITER_CONTROLS = ['edit-title', 'edit-body', 'edit-submit', 'keyword-input', 'keyword-submit', 'keyword-remove', 'remind-input',
  'remind-submit', 'attachment-file', 'attachment-submit', 'attachment-remove', 'delete-note', 'pin', 'unpin'];

export async function readDetail(page: Page): Promise<Detail> {
  await expect(tid(page, 'note-detail'), 'note-detail').toHaveCount(1);
  const d = await page.evaluate((controls) => {
    const root = document.querySelector('[data-testid="note-detail"]')!;
    const one = (id: string, from: ParentNode = root) => from.querySelector(`[data-testid="${id}"]`) as HTMLElement | null;
    const href = (el: Element | null) => (el?.hasAttribute('href') ? new URL((el as HTMLAnchorElement).href).pathname + new URL((el as HTMLAnchorElement).href).search : null);
    return {
      id: Number(root.getAttribute('data-note-id') ?? NaN),
      title: (one('note-title')?.textContent ?? '').trim(),
      body: one('note-body')?.innerText ?? '',
      version: Number(one('note-version')?.getAttribute('data-version') ?? NaN),
      updatedAt: one('note-updated-at')?.getAttribute('data-updated-at') ?? null,
      author: one('note-author')?.getAttribute('data-email') ?? null,
      pinned: one('note-pinned')?.getAttribute('data-pinned') ?? null,
      remindOn: one('note-remind-on')?.getAttribute('data-remind-on') ?? null,
      keywords: Array.from(root.querySelectorAll('[data-testid="keyword"]')).map((k) => k.getAttribute('data-word') ?? ''),
      notebookHref: href(one('notebook-link', document)),
      historyHref: href(one('history-link', document)),
      attachments: Array.from(document.querySelectorAll('[data-testid="attachment"]')).map((a) => ({
        id: Number(a.getAttribute('data-attachment-id') ?? NaN),
        name: (a.querySelector('[data-testid="attachment-link"]')?.textContent ?? '').trim(),
        href: href(a.querySelector('[data-testid="attachment-link"]')),
        bytes: Number(a.querySelector('[data-testid="attachment-size"]')?.getAttribute('data-bytes') ?? NaN),
        removable: a.querySelector('[data-testid="attachment-remove"]') !== null,
      })),
      buttons: controls.filter((c) => document.querySelector(`[data-testid="${c}"]`) !== null),
    };
  }, WRITER_CONTROLS);
  return { ...d, title: oneLine(d.title), body: norm(d.body), attachments: d.attachments.map((a) => ({ ...a, name: oneLine(a.name) })) };
}

export type MemberRow = { userId: number; email: string | null; role: string | null; text: string; controls: string[] };

export const readMembers = (page: Page): Promise<MemberRow[]> =>
  tid(page, 'member-row').evaluateAll((rows) =>
    rows.map((r) => ({
      userId: Number(r.getAttribute('data-user-id') ?? NaN),
      email: r.getAttribute('data-email'),
      role: r.getAttribute('data-role'),
      text: (r as HTMLElement).innerText,
      controls: ['role-select', 'role-submit', 'remove-member', 'transfer-owner'].filter((c) => r.querySelector(`[data-testid="${c}"]`)),
    })),
  );

export const memberRow = (page: Page, userId: number) => page.locator(`[data-testid="member-row"][data-user-id="${userId}"]`);

export type VersionRow = { version: number; author: string | null; createdAt: string | null; href: string | null; restore: boolean };

export const readVersions = (page: Page): Promise<VersionRow[]> =>
  tid(page, 'version-row').evaluateAll((rows) =>
    rows.map((r) => {
      const link = r.querySelector('[data-testid="version-link"]') as HTMLAnchorElement | null;
      return {
        version: Number(r.getAttribute('data-version') ?? NaN),
        author: r.getAttribute('data-author'),
        createdAt: r.getAttribute('data-created-at'),
        href: link?.hasAttribute('href') ? new URL(link.href).pathname : null,
        restore: r.querySelector('[data-testid="restore"]') !== null,
      };
    }),
  );

export type ReminderRow = { noteId: number; remindOn: string | null; overdue: string | null; href: string | null };

export const readReminders = (page: Page): Promise<ReminderRow[]> =>
  tid(page, 'reminder-row').evaluateAll((rows) =>
    rows.map((r) => {
      const id = r.getAttribute('data-note-id') ?? '';
      const link = Array.from(r.querySelectorAll('a')).find((a) => new URL(a.href).pathname === `/notes/${id}`) ?? null;
      return {
        noteId: Number(id || NaN),
        remindOn: r.getAttribute('data-remind-on'),
        overdue: r.getAttribute('data-overdue'),
        href: link ? new URL(link.href).pathname : null,
      };
    }),
  );

export type KeywordFilter = { word: string | null; count: number; href: string | null };

export const readKeywordFilters = (page: Page): Promise<KeywordFilter[]> =>
  tid(page, 'keyword-filter').evaluateAll((links) =>
    links.map((a) => ({
      word: a.getAttribute('data-word'),
      count: Number(a.getAttribute('data-count') ?? NaN),
      href: a.hasAttribute('href') ? (a as HTMLAnchorElement).href : null,
    })),
  );

/** Parcourt une liste par `next-page` ; `between` s'exécute entre deux pages. */
export async function walk<T>(page: Page, path: string, read: (p: Page) => Promise<T[]>, between?: (page: number) => Promise<void>): Promise<T[][]> {
  await open(page, path);
  const pages = [await read(page)];
  while ((await tid(page, 'next-page').count()) > 0) {
    if (pages.length > 200) throw new Error(`${path} : la pagination ne s'arrête pas`);
    await between?.(pages.length);
    await clickNav(page, tid(page, 'next-page').first());
    pages.push(await read(page));
  }
  return pages;
}

/* ---------- Actions par les pages ---------- */

export async function createNotebookByPage(page: Page, name: string): Promise<number> {
  await open(page, '/');
  await setField(tid(page, 'notebook-name'), name);
  await submit(page, tid(page, 'notebook-submit'));
  return idIn(page, '/notebooks/');
}

export async function tryCreateNote(page: Page, nb: number, title: string, body: string): Promise<void> {
  await open(page, `/notebooks/${nb}`);
  await setField(tid(page, 'new-note-title'), title);
  await setField(tid(page, 'new-note-body'), body);
  await submit(page, tid(page, 'new-note-submit'));
}

export async function createNoteByPage(page: Page, nb: number, title: string, body: string): Promise<number> {
  await tryCreateNote(page, nb, title, body);
  return idIn(page, '/notes/');
}

/** Ouvre la note, remplit le formulaire de modification (sans l'envoyer). */
export async function fillEdit(page: Page, id: number, title: string, body: string): Promise<void> {
  await open(page, `/notes/${id}`);
  await setField(tid(page, 'edit-title'), title);
  await setField(tid(page, 'edit-body'), body);
}

export async function editByPage(page: Page, id: number, title: string, body: string): Promise<void> {
  await fillEdit(page, id, title, body);
  await submit(page, tid(page, 'edit-submit'));
}

/** Clique un bouton de la page d'une note. */
export async function clickOnNote(page: Page, id: number, button: string): Promise<void> {
  await open(page, `/notes/${id}`);
  await submit(page, tid(page, button).first());
}

export async function addKeywordByPage(page: Page, id: number, word: string): Promise<void> {
  await open(page, `/notes/${id}`);
  await setField(tid(page, 'keyword-input'), word);
  await submit(page, tid(page, 'keyword-submit'));
}

export async function remindByPage(page: Page, id: number, date: string): Promise<void> {
  await open(page, `/notes/${id}`);
  const input = tid(page, 'remind-input');
  // Un champ de date n'accepte pas une saisie mal formée : on le remet en texte, la validation jugée est celle du serveur.
  await input.evaluate((el) => el.setAttribute('type', 'text'));
  await setField(input, date);
  await submit(page, tid(page, 'remind-submit'));
}

/** Joint un fichier par le formulaire de la page de la note. */
export async function tryAttach(page: Page, id: number, file: FilePart): Promise<void> {
  await open(page, `/notes/${id}`);
  await tid(page, 'attachment-file').setInputFiles(file);
  await submit(page, tid(page, 'attachment-submit'));
}

/** Joint un fichier qui doit être accepté ; rend la pièce jointe ajoutée. */
export async function attach(page: Page, id: number, file: FilePart): Promise<Attachment> {
  await open(page, `/notes/${id}`);
  const before = (await readDetail(page)).attachments.map((a) => a.id);
  await tid(page, 'attachment-file').setInputFiles(file);
  await submit(page, tid(page, 'attachment-submit'));
  await expectNoFormError(page);
  await open(page, `/notes/${id}`);
  const added = (await readDetail(page)).attachments.filter((a) => !before.includes(a.id));
  expect(added, `pièce jointe « ${file.name} » ajoutée`).toHaveLength(1);
  return added[0];
}

/** Télécharge par le lien de la page, avec les cookies de `request`, sans suivre les redirections. */
export function download(request: APIRequestContext, href: string): Promise<APIResponse> {
  return request.get(href, { maxRedirects: 0, failOnStatusCode: false });
}

/** Un fichier aux octets pseudo-aléatoires fixes (toutes les valeurs de 0 à 255 y passent). */
export function bytes(length: number, name = 'fichier.bin', seed = 1, mimeType = 'application/octet-stream'): FilePart {
  const out = Buffer.alloc(length);
  let s = (seed * 2654435761) >>> 0 || 1;
  for (let i = 0; i < length; i++) {
    s ^= s << 13; s >>>= 0; s ^= s >>> 17; s ^= s << 5; s >>>= 0;
    out[i] = s & 0xff;
  }
  return { name, mimeType, buffer: out };
}

export const MAX_BYTES = 2_097_152;

export { sleep };
