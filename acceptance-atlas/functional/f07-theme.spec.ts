import { test, expect } from '../lib/fixtures';
import { annexPages, chooseTheme, citiesUrl, open, raw, tid } from '../lib/app';

/** F7 : thème clair, sombre ou système (3.5), retenu par cookie, appliqué dès le HTML du serveur. */

const themeInHtml = (html: string) => /<html\b[^>]*\bdata-theme\s*=\s*["']?([a-z]+)/i.exec(html)?.[1] ?? null;

test('F7-01 Par défaut, chaque page porte data-theme="system" sur l\'élément html, dès le HTML du serveur', async ({ visitor, data }) => {
  const { request } = await visitor();
  for (const p of annexPages(data)) {
    const res = await raw(request, p.path);
    expect(res.status(), p.path).toBe(200);
    expect(themeInHtml(await res.text()), p.label).toBe('system');
  }
});

test('F7-02 Le choix du thème propose light, dark et system', async ({ visitor }) => {
  const { page } = await visitor();
  await open(page, '/');
  const ctl = tid(page, 'theme-select').first();
  const values = await ctl.evaluate((el) => el.tagName === 'SELECT'
    ? Array.from((el as HTMLSelectElement).options).map((o) => o.value)
    : Array.from(el.querySelectorAll('[value]')).map((o) => o.getAttribute('value') ?? ''));
  expect(values.slice().sort()).toEqual(['dark', 'light', 'system']);
  await expect(tid(page, 'theme-submit').first(), 'theme-submit sans JavaScript').toBeVisible();
});

test('F7-03 Sans JavaScript : le formulaire applique le thème et revient à la page d\'origine, adresse comprise', async ({ visitor }) => {
  const { page } = await visitor();
  const from = citiesUrl({ q: 'sa', sort: 'name', page: 2 });
  await open(page, from);
  await chooseTheme(page, 'dark');
  const u = new URL(page.url());
  expect(u.pathname + u.search, 'retour à la page d\'origine').toBe(from);
  await chooseTheme(page, 'light');
  expect(new URL(page.url()).pathname).toBe('/cities');
  await open(page, '/about');
  await chooseTheme(page, 'system');
  expect(new URL(page.url()).pathname).toBe('/about');
});

test('F7-04 Le thème choisi est rendu par le serveur sur toutes les pages (pas d\'éclair d\'un autre thème)', async ({ visitor, data }) => {
  const { page, request } = await visitor();
  await open(page, '/');
  await chooseTheme(page, 'dark');
  for (const p of annexPages(data)) expect(themeInHtml(await (await raw(request, p.path)).text()), p.label).toBe('dark');
  await chooseTheme(page, 'light');
  for (const p of annexPages(data)) expect(themeInHtml(await (await raw(request, p.path)).text()), p.label).toBe('light');
});

test('F7-05 Le thème est retenu d\'une visite à l\'autre (cookie persistant)', async ({ visitor }) => {
  const a = await visitor();
  await open(a.page, '/');
  await chooseTheme(a.page, 'dark');
  // Une nouvelle visite ne garde que les cookies persistants.
  const state = await a.context.storageState();
  state.cookies = state.cookies.filter((c) => c.expires > Date.now() / 1000 + 86400);
  const b = await visitor({ storageState: state });
  await open(b.page, '/countries');
  await expect(b.page.locator('html')).toHaveAttribute('data-theme', 'dark');
});
