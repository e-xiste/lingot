import { test, expect } from '../lib/fixtures';
import { annexPages, open, tid, visit } from '../lib/app';
import { NARROW } from '../lib/env';

/** F8 : navigation principale et éléments communs à toutes les pages (annexe A, règles communes). */

const NAV = ['/', '/cities', '/countries', '/about'];

test('F8-01 Toute page contient la navigation principale, avec des liens vers /, /cities, /countries et /about', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const p of annexPages(data)) {
    await open(page, p.path);
    const nav = tid(page, 'nav');
    await expect(nav, `${p.label} : un élément nav`).toHaveCount(1);
    const hrefs = await nav.locator('a[href]').evaluateAll((els) => els.map((a) => new URL(a.getAttribute('href') ?? '', location.href).pathname));
    for (const h of NAV) expect(hrefs, `${p.label} : lien vers ${h}`).toContain(h);
  }
});

test('F8-02 Grand écran : les liens de navigation sont visibles en barre, sans bouton de tiroir', async ({ visitor, data }) => {
  const { page } = await visitor({ javaScript: true });
  for (const p of annexPages(data)) {
    await open(page, p.path);
    for (const h of NAV) {
      await expect(tid(page, 'nav').locator(`a[href="${h}"]`).first(), `${p.label} : ${h} visible`).toBeVisible();
    }
    await expect(tid(page, 'nav-toggle'), `${p.label} : pas de bouton de tiroir sur grand écran`).toBeHidden();
  }
});

test('F8-03 Petit écran sans JavaScript : la navigation reste visible', async ({ visitor, data }) => {
  const { page } = await visitor({ viewport: NARROW });
  for (const p of annexPages(data)) {
    await open(page, p.path);
    for (const h of NAV) {
      const links = page.locator(`[data-testid="nav"] a[href="${h}"], [data-testid="nav-drawer"] a[href="${h}"]`);
      const visible = await links.evaluateAll((els) => els.some((e) => {
        const r = e.getBoundingClientRect();
        const s = getComputedStyle(e);
        return r.width > 0 && r.height > 0 && s.visibility !== 'hidden';
      }));
      expect(visible, `${p.label} : lien ${h} visible à 375 px sans JavaScript`).toBe(true);
    }
  }
});

test('F8-04 Toute page contient le champ « Aller à » et le choix du thème', async ({ visitor, data }) => {
  const { page } = await visitor();
  for (const p of annexPages(data)) {
    await open(page, p.path);
    await expect(tid(page, 'goto-input'), p.label).toHaveCount(1);
    await expect(tid(page, 'theme-select').first(), p.label).toBeVisible();
  }
});

test('F8-05 Une page qui n\'existe pas répond 404', async ({ visitor }) => {
  const { page } = await visitor();
  for (const path of ['/nexiste-pas', '/cities/12345678901', '/countries/xx/yy', '/about/plus']) {
    expect(await visit(page, path), path).toBe(404);
  }
});
