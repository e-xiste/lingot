import type { Page } from '@playwright/test';
import { test, expect } from '../lib/fixtures';
import { cityPage, open, tid } from '../lib/app';
import { expectFocusOn } from '../lib/keyboard';

/** K1 : onglets de la ville, motif APG Tabs, activation automatique. JavaScript actif. */

const TABS = ['overview', 'figures', 'corrections'] as const;
async function expectActive(page: Page, active: (typeof TABS)[number]): Promise<void> {
  for (const t of TABS) {
    await expect(tid(page, `tab-${t}`), `tab-${t}`).toHaveAttribute('aria-selected', t === active ? 'true' : 'false');
    if (t === active) await expect(tid(page, `panel-${t}`), `panel-${t} visible`).toBeVisible();
    else await expect(tid(page, `panel-${t}`), `panel-${t} masqué`).toBeHidden();
  }
}

test('K1-01 Rôles : tablist, trois tab, trois tabpanel ; aria-selected sur l\'onglet actif', async ({ visitor, data }) => {
  const { page } = await visitor({ javaScript: true });
  await open(page, cityPage(data.cases.cities.lyon));
  for (const t of TABS) {
    await expect(tid(page, `tab-${t}`)).toHaveAttribute('role', 'tab');
    await expect(tid(page, `panel-${t}`)).toHaveAttribute('role', 'tabpanel');
    const inList = await tid(page, `tab-${t}`).evaluate((e) => !!e.closest('[role="tablist"]'));
    expect(inList, `tab-${t} dans un role=tablist`).toBe(true);
  }
  await expectActive(page, 'overview');
});

test('K1-02 Flèches droite et gauche : déplacent le focus et activent l\'onglet', async ({ visitor, data }) => {
  const { page } = await visitor({ javaScript: true });
  await open(page, cityPage(data.cases.cities.lyon));
  await tid(page, 'tab-overview').focus();
  await page.keyboard.press('ArrowRight');
  await expectFocusOn(page, tid(page, 'tab-figures'), 'focus sur tab-figures');
  await expectActive(page, 'figures');
  await page.keyboard.press('ArrowRight');
  await expectFocusOn(page, tid(page, 'tab-corrections'), 'focus sur tab-corrections');
  await expectActive(page, 'corrections');
  await page.keyboard.press('ArrowLeft');
  await expectFocusOn(page, tid(page, 'tab-figures'), 'retour sur tab-figures');
  await expectActive(page, 'figures');
  await page.keyboard.press('ArrowLeft');
  await expectFocusOn(page, tid(page, 'tab-overview'), 'retour sur tab-overview');
  await expectActive(page, 'overview');
});

test('K1-03 Home et End : premier et dernier onglet, activés', async ({ visitor, data }) => {
  const { page } = await visitor({ javaScript: true });
  await open(page, cityPage(data.cases.cities.lyon));
  await tid(page, 'tab-overview').focus();
  await page.keyboard.press('End');
  await expectFocusOn(page, tid(page, 'tab-corrections'), 'End : dernier onglet');
  await expectActive(page, 'corrections');
  await page.keyboard.press('Home');
  await expectFocusOn(page, tid(page, 'tab-overview'), 'Home : premier onglet');
  await expectActive(page, 'overview');
});

test('K1-04 Clic sur un onglet : un seul panneau visible, celui de l\'onglet', async ({ visitor, data }) => {
  const { page } = await visitor({ javaScript: true });
  await open(page, cityPage(data.cases.cities.lyon, 'corrections'));
  await expectActive(page, 'corrections');
  await tid(page, 'tab-figures').click();
  await expectActive(page, 'figures');
  await tid(page, 'tab-overview').click();
  await expectActive(page, 'overview');
});
