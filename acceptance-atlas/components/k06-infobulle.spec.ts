import type { Locator, Page } from '@playwright/test';
import { test, expect } from '../lib/fixtures';
import { open, tid } from '../lib/app';
import { THOUSANDS } from '../lib/env';
import type { Dataset } from '../lib/dataset';

/**
 * K6 : chiffre abrégé, motif APG Tooltip. Le contrat ne dit pas sur quelle page paraît un nombre abrégé :
 * la suite prend le premier `abbr-number` visible parmi l'accueil, la page du pays principal, celle de la ville la
 * plus peuplée, la liste des pays et celle des villes. JavaScript actif.
 */

async function findAbbr(page: Page, data: Dataset): Promise<{ abbr: Locator; tip: Locator; path: string }> {
  const top = data.topCities()[0];
  for (const path of ['/', `/countries/${data.topCountries()[0].code}`, `/countries/${data.cases.big}`, `/cities/${top.id}`, '/countries', '/cities']) {
    await open(page, path);
    const all = tid(page, 'abbr-number');
    for (let i = 0; i < (await all.count()); i++) {
      if (!(await all.nth(i).isVisible())) continue;
      const abbr = all.nth(i);
      const ids = await abbr.evaluate((el) => {
        const own = el.getAttribute('aria-describedby');
        const inner = el.querySelector('[aria-describedby]')?.getAttribute('aria-describedby');
        return (own ?? inner ?? '').split(/\s+/).filter(Boolean);
      });
      const tipId = (await Promise.all(ids.map(async (id) => ((await page.locator(`[id="${id}"]`).getAttribute('data-testid')) === 'abbr-tooltip' ? id : null)))).find(Boolean);
      expect(tipId, `${path} : abbr-number relié à son abbr-tooltip par aria-describedby (${ids.join(' ') || 'aucun'})`).toBeTruthy();
      return { abbr, tip: page.locator(`[id="${tipId}"]`), path };
    }
  }
  throw new Error('aucun nombre abrégé (abbr-number) visible sur les pages parcourues');
}

const EXACT = new RegExp(`\\d{1,3}(${THOUSANDS}\\d{3})+`);

test('K6-01 Survol : l\'infobulle role=tooltip montre la valeur exacte, Échap la masque', async ({ visitor, data }) => {
  const { page } = await visitor({ javaScript: true });
  const { abbr, tip } = await findAbbr(page, data);
  await expect(tip).toHaveAttribute('role', 'tooltip');
  await expect(tip, 'masquée au départ').toBeHidden();
  await abbr.hover();
  await expect(tip, 'visible au survol').toBeVisible();
  expect((await tip.textContent()) ?? '', 'valeur exacte, en français').toMatch(EXACT);
  await page.keyboard.press('Escape');
  await expect(tip, 'Échap la masque').toBeHidden();
});

test('K6-02 Focus clavier : l\'infobulle paraît au focus, Échap la masque', async ({ visitor, data }) => {
  const { page } = await visitor({ javaScript: true });
  const { abbr, tip } = await findAbbr(page, data);
  await page.mouse.move(0, 0);
  // Atteindre le chiffre au clavier.
  let reached = false;
  for (let i = 0; i < 80 && !reached; i++) {
    await page.keyboard.press('Tab');
    reached = await abbr.evaluate((el) => { const a = document.activeElement; return !!a && (a === el || el.contains(a)); });
  }
  expect(reached, 'le chiffre abrégé reçoit le focus au clavier').toBe(true);
  await expect(tip, 'visible au focus').toBeVisible();
  await page.keyboard.press('Escape');
  await expect(tip, 'Échap la masque').toBeHidden();
});
