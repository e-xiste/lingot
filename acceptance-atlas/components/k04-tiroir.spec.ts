import { test, expect } from '../lib/fixtures';
import { annexPages, open, pathOf, tid } from '../lib/app';
import { NARROW } from '../lib/env';
import { expectFocusOn, expectFocusTrapped, focusInside, isModalDialog } from '../lib/keyboard';

/** K4 : tiroir de navigation sous 768 px, même comportement que le dialogue modal. JavaScript actif, 375 px. */

const NAV = ['/', '/cities', '/countries', '/about'];

test('K4-01 À 375 px, nav-toggle ouvre le tiroir nav-drawer, modal et nommé, focus dedans, avec les liens de navigation', async ({ visitor, data }) => {
  const { page } = await visitor({ javaScript: true, viewport: NARROW });
  for (const p of annexPages(data)) {
    await open(page, p.path);
    const toggle = tid(page, 'nav-toggle');
    await expect(toggle, `${p.label} : bouton visible`).toBeVisible();
    await expect(tid(page, 'nav-drawer'), `${p.label} : tiroir fermé au départ`).toBeHidden();
    await toggle.click();
    const drawer = tid(page, 'nav-drawer');
    await expect(drawer).toBeVisible();
    const m = await isModalDialog(drawer);
    expect(m.role, 'role="dialog" ou élément dialog').toBe(true);
    expect(m.modal, 'aria-modal="true"').toBe(true);
    expect(m.name, 'tiroir nommé').not.toBe('');
    await expect.poll(() => focusInside(page, drawer), { message: 'focus dans le tiroir' }).toBe(true);
    for (const h of NAV) await expect(drawer.locator(`a[href="${h}"]`).first(), `lien ${h} dans le tiroir`).toBeVisible();
  }
});

test('K4-02 Tab et Maj+Tab restent dans le tiroir', async ({ visitor }) => {
  const { page } = await visitor({ javaScript: true, viewport: NARROW });
  await open(page, '/cities');
  await tid(page, 'nav-toggle').click();
  await expect(tid(page, 'nav-drawer')).toBeVisible();
  await expectFocusTrapped(page, tid(page, 'nav-drawer'));
});

test('K4-03 Échap ferme le tiroir et rend le focus à nav-toggle', async ({ visitor }) => {
  const { page } = await visitor({ javaScript: true, viewport: NARROW });
  await open(page, '/about');
  const toggle = tid(page, 'nav-toggle');
  await toggle.click();
  await expect(tid(page, 'nav-drawer')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(tid(page, 'nav-drawer')).toBeHidden();
  await expectFocusOn(page, toggle, 'focus rendu à nav-toggle');
});

test('K4-04 Un lien du tiroir mène à sa page', async ({ visitor }) => {
  const { page } = await visitor({ javaScript: true, viewport: NARROW });
  await open(page, '/about');
  await tid(page, 'nav-toggle').click();
  await Promise.all([page.waitForURL((u) => u.pathname === '/countries'), tid(page, 'nav-drawer').locator('a[href="/countries"]').first().click()]);
  expect(pathOf(page)).toBe('/countries');
  await expect(tid(page, 'country-row').first()).toBeVisible();
});
