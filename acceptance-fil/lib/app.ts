import { expect, type APIResponse, type Frame, type Locator, type Page, type Response as PwResponse } from '@playwright/test';
import { sleep, uid } from './env';

/**
 * Gestes de l'application, écrits d'après le contrat seul : data-testid, attributs data-* et URL
 * (annexe A). Aucun geste ne dépend d'un texte libre ni du balisage.
 */
export type Creds = { email: string; password: string };
export type Account = Creds & { handle: string; name: string };

export const PASSWORD = 'Motdepasse-123';

/** Identifiant public neuf : 15 caractères au plus, commençant par « z » (aucun compte du jeu). */
export const newHandle = (prefix = '') => `z${prefix.slice(0, 2)}${uid()}`;

export function newAccount(over: Partial<Account> = {}): Account {
  const handle = over.handle ?? newHandle();
  return { email: `${uid()}@example.test`, password: PASSWORD, handle, name: `Compte ${handle}`, ...over };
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

/* ---------- Comptes ---------- */

export async function fillSignup(page: Page, c: Account): Promise<void> {
  await setField(tid(page, 'signup-email'), c.email);
  await setField(tid(page, 'signup-password'), c.password);
  await setField(tid(page, 'signup-handle'), c.handle);
  await setField(tid(page, 'signup-name'), c.name);
}

/** Envoie le formulaire d'inscription et s'arrête à la page affichée ensuite. */
export async function trySignup(page: Page, c: Account): Promise<void> {
  await open(page, '/signup');
  await fillSignup(page, c);
  await submit(page, tid(page, 'signup-submit'));
}

export async function signup(page: Page, c: Account): Promise<void> {
  await trySignup(page, c);
  await expectPath(page, '/');
  await expectUser(page, c.handle);
}

export async function tryLogin(page: Page, c: Creds): Promise<void> {
  await open(page, '/login');
  await setField(tid(page, 'login-email'), c.email);
  await setField(tid(page, 'login-password'), c.password);
  await submit(page, tid(page, 'login-submit'));
}

export async function login(page: Page, c: Account): Promise<void> {
  await tryLogin(page, c);
  await expectPath(page, '/');
  await expectUser(page, c.handle);
}

export async function expectUser(page: Page, handle: string): Promise<void> {
  await expect(tid(page, 'current-user').first()).toHaveAttribute('data-handle', handle);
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

/** Réponse HTTP d'une action refusée à un anonyme : redirection vers /login, 401 ou 403. */
export function expectRefusedAnonymous(res: APIResponse, label: string): void {
  const s = res.status();
  if ([401, 403].includes(s)) return;
  expect([301, 302, 303, 307, 308], `${label} : redirection, 401 ou 403`).toContain(s);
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

/* ---------- Messages ---------- */

export type PostRow = {
  id: number; handle: string | null; href: string | null; name: string; text: string; date: string | null; dateHref: string | null;
  likes: number; replies: number; reply: null | { to: string | null; deleted: boolean }; buttons: string[];
};

/** Texte comparable : fins de ligne unifiées, espaces de mise en page du gabarit réduits. */
export function norm(s: string): string {
  return s.replace(/\r\n?/g, '\n').split('\n').map((l) => l.replace(/[ \t ]+/g, ' ').trim()).filter((l) => l !== '').join('\n');
}

/** Lit les messages affichés sous `root`, dans l'ordre de la page. */
export async function readPosts(root: Page | Locator): Promise<PostRow[]> {
  const rows = await tid(root, 'post').evaluateAll((posts) =>
    posts.map((post) => {
      const one = (id: string) => post.querySelector(`[data-testid="${id}"]`);
      const href = (el: Element | null) => (el?.hasAttribute('href') ? new URL((el as HTMLAnchorElement).href).pathname : null);
      const count = (id: string) => Number(one(id)?.getAttribute('data-count') ?? NaN);
      const reply = one('reply-to');
      const text = one('post-text') as HTMLElement | null;
      return {
        id: Number(post.getAttribute('data-post-id') ?? NaN),
        handle: one('post-author')?.getAttribute('data-handle') ?? null,
        href: href(one('post-author')),
        name: (one('post-author-name')?.textContent ?? '').trim(),
        text: text ? text.innerText : '',
        date: one('post-date')?.getAttribute('data-created-at') ?? null,
        dateHref: href(one('post-date')),
        likes: count('like-count'),
        replies: count('reply-count'),
        reply: reply ? { to: reply.getAttribute('data-post-id'), deleted: reply.getAttribute('data-deleted') === 'true' } : null,
        buttons: ['like', 'unlike', 'delete'].filter((b) => one(b)),
      };
    }),
  );
  return rows.map((r) => ({ ...r, text: norm(r.text) }));
}

export const ids = (rows: { id: number }[]) => rows.map((r) => r.id);

/** Le message `id` dans la page (le premier, s'il paraît deux fois). */
export const postIn = (root: Page | Locator, id: number): Locator => root.locator(`[data-testid="post"][data-post-id="${id}"]`).first();

/** Les messages de la page détaillée : le message lui-même, puis ses réponses. */
export async function readDetail(page: Page): Promise<{ post: PostRow; replies: PostRow[] }> {
  const detail = await readPosts(tid(page, 'post-detail'));
  expect(detail, 'post-detail contient un seul post').toHaveLength(1);
  return { post: detail[0], replies: await readPosts(tid(page, 'replies')) };
}

/** Parcourt une liste par `next-page` ; `between` s'exécute entre deux pages. */
export async function walk<T>(page: Page, path: string, read: (p: Page) => Promise<T[]>, between?: (page: number) => Promise<void>): Promise<T[][]> {
  await open(page, path);
  const pages = [await read(page)];
  while ((await tid(page, 'next-page').count()) > 0) {
    if (pages.length > 50) throw new Error(`${path} : la pagination ne s'arrête pas`);
    await between?.(pages.length);
    await clickNav(page, tid(page, 'next-page').first());
    pages.push(await read(page));
  }
  return pages;
}

export const readAccounts = (page: Page): Promise<string[]> =>
  tid(page, 'account-row').evaluateAll((rows) => rows.map((r) => r.getAttribute('data-handle') ?? ''));

/** Publie par le formulaire de `/` et rend l'identifiant du message en tête du fil. */
export async function publishByForm(page: Page, text: string): Promise<number> {
  await open(page, '/');
  await setField(tid(page, 'post-body'), text);
  await submit(page, tid(page, 'post-submit'));
  await expectPath(page, '/');
  return (await readPosts(page))[0]?.id;
}

export async function countOf(root: Page | Locator, id: string): Promise<number> {
  return Number((await tid(root, id).first().getAttribute('data-count')) ?? NaN);
}

export async function profileCounts(page: Page, handle: string): Promise<{ posts: number; followers: number; following: number }> {
  await open(page, `/u/${handle}`);
  return { posts: await countOf(page, 'post-count'), followers: await countOf(page, 'follower-count'), following: await countOf(page, 'following-count') };
}

/* ---------- Notifications ---------- */

export type NotificationRow = { kind: string | null; actor: string | null; unread: string | null; post: number | null };

export const readNotifications = (page: Page): Promise<NotificationRow[]> =>
  tid(page, 'notification').evaluateAll((rows) =>
    rows.map((r) => ({
      kind: r.getAttribute('data-kind'),
      actor: r.getAttribute('data-actor'),
      unread: r.getAttribute('data-unread'),
      // Absent pour `follow` ; un attribut vide dit la même chose.
      post: Number(r.getAttribute('data-post-id') || 0) || null,
    })),
  );
