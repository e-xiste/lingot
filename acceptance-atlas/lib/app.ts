import { expect, type APIRequestContext, type APIResponse, type Frame, type Locator, type Page, type Response as PwResponse } from '@playwright/test';
import { BASE_URL, frenchInt, sleep } from './env';

/**
 * Gestes de l'application, écrits d'après le contrat seul : data-testid, attributs data-* et URL
 * (annexe A). Aucun geste ne dépend d'un texte libre ni du balisage.
 */
export const tid = (root: Page | Locator, id: string): Locator => root.getByTestId(id);
export const pathOf = (page: Page): string => new URL(page.url()).pathname;
export const paramsOf = (page: Page): URLSearchParams => new URL(page.url()).searchParams;

/** Les pages de l'annexe A, hors confirmation du retrait (elle demande une proposition). */
export function annexPages(d: { cases: { big: string; cities: Record<string, number> } }): { label: string; path: string }[] {
  return [
    { label: 'accueil', path: '/' },
    { label: 'pays', path: '/countries' },
    { label: 'un pays', path: `/countries/${d.cases.big}` },
    { label: 'villes', path: '/cities' },
    { label: 'une ville', path: `/cities/${d.cases.cities.lyon}` },
    { label: 'à propos', path: '/about' },
  ];
}

export function citiesUrl(params: Record<string, string | number | undefined> = {}, base = '/cities'): string {
  const u = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) if (v !== undefined) u.set(k, String(v));
  const s = u.toString();
  return s ? `${base}?${s}` : base;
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

/** Remplit un champ, sans les limites posées côté navigateur (un champ date ou nombre devient texte). */
export async function setField(field: Locator, value: string): Promise<void> {
  await field.evaluate((el) => {
    for (const a of ['maxlength', 'minlength', 'pattern', 'required', 'min', 'max', 'step']) el.removeAttribute(a);
    if (el.tagName === 'INPUT' && ['email', 'date', 'number', 'search', 'url', 'tel'].includes((el.getAttribute('type') || '').toLowerCase())) el.setAttribute('type', 'text');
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

/** Texte comparable : espaces de mise en page réduits. */
export function norm(s: string): string {
  return s.replace(/\r\n?/g, '\n').split('\n').map((l) => l.replace(/[ \t]+/g, ' ').trim()).filter((l) => l !== '').join('\n');
}

/* ---------- Villes ---------- */

/** Identifiants des lignes `city-row` affichées, dans l'ordre. */
export async function rowIds(page: Page): Promise<number[]> {
  return (await tid(page, 'city-row').evaluateAll((els) => els.map((e) => e.getAttribute('data-city-id')))).map(Number);
}

export async function resultCount(page: Page): Promise<number> {
  const v = await tid(page, 'result-count').getAttribute('data-count');
  expect(v, 'result-count porte data-count').toMatch(/^\d+$/);
  return Number(v);
}

/** Vérifie qu'une liste refusée n'affiche aucune ligne et un form-error. */
export async function expectRefusedList(page: Page): Promise<void> {
  await expectFormError(page);
  await expect(tid(page, 'city-row'), 'aucune ligne').toHaveCount(0);
}

/**
 * Le nombre `n` est montré en français : écrit en entier dans `loc`, ou abrégé (`abbr-number`) dans `loc`
 * avec la valeur exacte dans son infobulle `abbr-tooltip`.
 */
export async function expectShownNumber(page: Page, loc: Locator, n: number): Promise<void> {
  const re = frenchInt(n);
  const text = (await loc.textContent()) ?? '';
  if (re.test(text)) return;
  const abbr = loc.getByTestId('abbr-number');
  if ((await abbr.count()) > 0) {
    const ids = ((await abbr.first().getAttribute('aria-describedby')) ?? '').split(/\s+/).filter(Boolean);
    const tips = [
      ...(await loc.getByTestId('abbr-tooltip').allTextContents()),
      ...(await Promise.all(ids.map((id) => page.locator(`[id="${id}"]`).first().textContent().catch(() => '')))),
    ].map((t) => t ?? '');
    if (tips.some((t) => re.test(t))) return;
    expect(tips.join(' | '), `l'infobulle du nombre abrégé montre ${n} en français`).toMatch(re);
  }
  expect(text, `${n} écrit en français (espace insécable entre les milliers)`).toMatch(re);
}

/* ---------- Thème ---------- */

/**
 * Choisit un thème avec le contrôle `theme-select` : un `select` (puis `theme-submit` s'il est visible), ou un
 * groupe de boutons (bouton ou case de valeur `value`, puis `theme-submit` s'il est visible).
 */
export async function chooseTheme(page: Page, value: 'light' | 'dark' | 'system'): Promise<void> {
  const ctl = tid(page, 'theme-select').first();
  const tag = await ctl.evaluate((e) => e.tagName);
  const submitBtn = tid(page, 'theme-submit').first();
  if (tag === 'SELECT') {
    await ctl.selectOption(value);
    if (await submitBtn.isVisible().catch(() => false)) await submitBtn.click();
  } else {
    const opt = ctl.locator(`[value="${value}"]`).first();
    const kind = ((await opt.getAttribute('type')) ?? '').toLowerCase();
    if (kind === 'radio') {
      await opt.check();
      if (await submitBtn.isVisible().catch(() => false)) await submitBtn.click();
    } else await opt.click();
  }
  await expect(page.locator('html'), `thème ${value} appliqué`).toHaveAttribute('data-theme', value);
  await page.waitForLoadState('load');
}

/* ---------- Propositions ---------- */

export type CorrectionInput = { field?: string; value?: string; comment?: string; date?: string };
export type CorrectionRow = { id: string; field: string; createdAt: string; text: string; own: boolean };

export const cityPage = (id: number, tab?: string) => `/cities/${id}${tab ? `?tab=${tab}` : ''}`;

/** Remplit le formulaire `correction-form` de la page ouverte (sans les limites du navigateur). */
export async function fillCorrection(page: Page, c: CorrectionInput): Promise<void> {
  const form = tid(page, 'correction-form');
  if (c.field !== undefined) {
    const sel = tid(form, 'correction-field');
    if (['name', 'population', 'country'].includes(c.field)) await sel.selectOption(c.field);
    else await sel.evaluate((el, v) => { const o = document.createElement('option'); o.value = v; o.textContent = v; el.appendChild(o); (el as HTMLSelectElement).value = v; }, c.field);
  }
  if (c.value !== undefined) await setField(tid(form, 'correction-value'), c.value);
  if (c.comment !== undefined) await setField(tid(form, 'correction-comment'), c.comment);
  if (c.date !== undefined) await setField(tid(form, 'correction-date'), c.date);
}

/** Propose une correction par le formulaire de la ville (page ouverte sur l'onglet des propositions). */
export async function propose(page: Page, cityId: number, c: CorrectionInput): Promise<void> {
  await open(page, cityPage(cityId, 'corrections'));
  await fillCorrection(page, { field: 'name', value: 'Valeur', ...c });
  await submit(page, tid(page, 'correction-submit'));
}

/** Propose et vérifie le succès : retour sur l'onglet des propositions ; rend l'identifiant de la nouvelle ligne. */
export async function proposeOk(page: Page, cityId: number, c: CorrectionInput = {}): Promise<string> {
  const before = new Set((await correctionsAt(page, cityId)).map((r) => r.id));
  await fillCorrection(page, { field: 'name', value: 'Valeur', ...c });
  await submit(page, tid(page, 'correction-submit'));
  expect(pathOf(page), 'redirection vers la ville').toBe(`/cities/${cityId}`);
  expect(paramsOf(page).get('tab'), 'onglet des propositions').toBe('corrections');
  const after = await corrections(page);
  const added = after.filter((r) => !before.has(r.id));
  expect(added.length, 'une proposition de plus').toBe(1);
  return added[0].id;
}

/** Lignes `correction-row` de la page ouverte. */
export async function corrections(page: Page | Locator): Promise<CorrectionRow[]> {
  return tid(page, 'correction-row').evaluateAll((els) =>
    els.map((e) => ({
      id: e.getAttribute('data-correction-id') ?? '',
      field: e.getAttribute('data-field') ?? '',
      createdAt: e.getAttribute('data-created-at') ?? '',
      text: (e as HTMLElement).innerText ?? e.textContent ?? '',
      own: e.querySelector('[data-testid="withdraw"]') !== null,
    })),
  );
}

/** Ouvre l'onglet des propositions d'une ville et rend ses lignes. */
export async function correctionsAt(page: Page, cityId: number): Promise<CorrectionRow[]> {
  await open(page, cityPage(cityId, 'corrections'));
  return corrections(page);
}

/** Réponse HTTP brute : statut, en-têtes et corps. */
export async function raw(request: APIRequestContext, path: string, headers: Record<string, string> = {}): Promise<APIResponse> {
  return request.get(`${BASE_URL}${path}`, { failOnStatusCode: false, maxRedirects: 0, headers });
}

/** Lit du JSON par HTTP. */
export async function getJson(request: APIRequestContext, path: string): Promise<{ status: number; body: any; type: string }> {
  const res = await request.get(`${BASE_URL}${path}`, { failOnStatusCode: false, maxRedirects: 0 });
  const text = await res.text();
  let body: unknown = null;
  try { body = JSON.parse(text); } catch { body = text; }
  return { status: res.status(), body, type: res.headers()['content-type'] ?? '' };
}

/** Le focus est-il dans `loc` (ou sur lui) ? */
export async function focusWithin(page: Page, loc: Locator): Promise<boolean> {
  const h = await loc.elementHandle();
  if (!h) return false;
  return page.evaluate((el) => { const a = document.activeElement; return !!a && (a === el || el.contains(a)); }, h);
}

/** data-testid de l'élément qui a le focus (ou de son plus proche ancêtre qui en porte un). */
export async function focusedTestId(page: Page): Promise<string | null> {
  return page.evaluate(() => document.activeElement?.closest('[data-testid]')?.getAttribute('data-testid') ?? null);
}
