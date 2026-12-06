import { test, expect, realClock } from '../lib/fixtures';
import { catalog, clickNav, currentRole, expectPath, norm, open, tid } from '../lib/app';
import { SVC } from '../lib/dataset';

test.afterAll(realClock);

test('F3 /static/app.css : 200, text/css, corps non vide', async ({ request }) => {
  const res = await request.get('/static/app.css');
  expect(res.status()).toBe(200);
  expect(res.headers()['content-type'] ?? '', 'Content-Type').toMatch(/^text\/css\b/i);
  expect((await res.body()).length, 'corps non vide').toBeGreaterThan(0);
});

test('F3 la page publique charge la feuille de style de l\'application, sans script ni style en ligne', async ({ visitor, request }) => {
  const { page } = await visitor();
  await open(page, '/');
  const found = await page.evaluate(() => ({
    sheets: Array.from(document.querySelectorAll('link[rel~="stylesheet"]')).map((l) => l.getAttribute('href') ?? ''),
    scripts: document.querySelectorAll('script').length,
    styles: document.querySelectorAll('style').length,
    inline: document.querySelectorAll('[style]').length,
  }));
  expect(found.sheets.filter((h) => h.startsWith('/static/app.css')), '<link rel="stylesheet" href="/static/app.css…">').not.toHaveLength(0);
  expect({ scripts: found.scripts, styles: found.styles, inline: found.inline }, 'ni <script>, ni <style>, ni attribut style').toEqual({
    scripts: 0, styles: 0, inline: 0,
  });
  // Le source lui-même ne contient aucune de ces balises (un analyseur de page pourrait en retirer).
  const html = await (await request.get('/')).text();
  expect(html, 'source sans <script>').not.toMatch(/<script[\s>]/i);
  expect(html, 'source sans <style>').not.toMatch(/<style[\s>]/i);
  // L'adresse exacte de la feuille (avec son éventuel suffixe de version) répond bien du CSS.
  const href = found.sheets.find((h) => h.startsWith('/static/app.css')) as string;
  const css = await request.get(href);
  expect(css.status(), `GET ${href}`).toBe(200);
  expect(css.headers()['content-type'] ?? '').toMatch(/^text\/css\b/i);
});

test('F3 catalogue : une carte par prestation active du jeu, triée par nom, avec durée, prix et lien', async ({ visitor, data }) => {
  const { page } = await visitor();
  const cards = await catalog(page);
  const imported = cards.filter((c) => c.id <= data.maxIds.service);
  expect(imported.map((c) => ({ id: c.id, name: c.name, minutes: c.minutes, price: c.price }))).toEqual(
    data.catalog.map((s) => ({ id: s.id, name: s.name, minutes: String(s.duration_min), price: s.price_cents })),
  );
  for (const c of imported) {
    expect(new URL(c.href ?? '', page.url()).pathname, `service-book-link de la carte ${c.id}`).toBe(`/services/${c.id}/slots`);
  }
  expect(new Set(cards.map((c) => c.id)).size, 'une seule carte par prestation').toBe(cards.length);
});

test('F3 une prestation inactive n\'apparaît pas au catalogue', async ({ visitor, data }) => {
  const { page } = await visitor();
  const cards = await catalog(page);
  expect(cards.map((c) => c.id)).not.toContain(SVC.inactive);
  expect(norm(await page.locator('body').textContent())).not.toContain(data.service(SVC.inactive).name);
});

test('F3 format des montants du catalogue : 0,00 € et 10000,00 €', async ({ visitor }) => {
  const { page } = await visitor();
  await open(page, '/');
  const text = async (id: number) =>
    (await tid(page.locator(`[data-testid="service-card"][data-service-id="${id}"]`), 'service-price').textContent() ?? '').trim();
  expect(await text(SVC.conseil)).toBe('0,00 €');
  expect(await text(SVC.montage)).toBe('10000,00 €');
  expect(await text(SVC.vidange)).toBe('19,90 €');
});

test('F3 visiteur anonyme : liens login-link et signup-link', async ({ visitor }) => {
  const { page } = await visitor();
  await open(page, '/');
  const href = async (id: string) => new URL((await tid(page, id).getAttribute('href')) ?? '', page.url()).pathname;
  expect(await href('login-link')).toBe('/login');
  expect(await href('signup-link')).toBe('/signup');
});

test('F3 client connecté : le catalogue reste visible, service-book-link mène aux créneaux', async ({ client, data }) => {
  const me = await client();
  const cards = await catalog(me.page);
  expect(cards.filter((c) => c.id <= data.maxIds.service).map((c) => c.id)).toEqual(data.catalog.map((s) => s.id));
  expect(await currentRole(me.page)).toBe('client');
  const card = me.page.locator(`[data-testid="service-card"][data-service-id="${SVC.vidange}"]`);
  await clickNav(me.page, tid(card, 'service-book-link'));
  await expectPath(me.page, `/services/${SVC.vidange}/slots`);
  await expect(tid(me.page, 'service-name')).toHaveText(data.service(SVC.vidange).name);
});
