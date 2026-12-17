import type { Page } from '@playwright/test';
import { test, expect, type Visitor, type VisitorOptions } from '../lib/fixtures';
import { annexPages, chooseTheme, open, proposeOk, raw, tid } from '../lib/app';
import { seriousViolations } from '../lib/axe';
import { NARROW } from '../lib/env';
import type { Dataset } from '../lib/dataset';

/**
 * A1, A2 : axe-core (WCAG 2.1 A et AA) sur chaque page de l'annexe A, thèmes clair et sombre : aucune violation
 * d'impact serious ou critical. A3 : mêmes règles, composants ouverts. A4 : langue fr. A5 : pas de défilement
 * horizontal à 375 px. JavaScript actif.
 */

type Theme = 'light' | 'dark';
/** Les pages de l'annexe A, confirmation du retrait comprise (une proposition est faite pour l'occasion). */
async function allPages(visitor: (o?: VisitorOptions) => Promise<Visitor>, data: Dataset, opts: VisitorOptions = {}) {
  const prep = await visitor();
  const city = data.cases.propo[39];
  const cid = await proposeOk(prep.page, city, { value: 'Pour l\'accessibilité', comment: 'Commentaire' });
  const v = await visitor({ javaScript: true, storageState: await prep.context.storageState(), ...opts });
  return {
    v,
    pages: [
      ...annexPages(data),
      { label: 'ville, onglet des propositions', path: `/cities/${city}?tab=corrections` },
      { label: 'ville, onglet des chiffres', path: `/cities/${data.cases.cities.lyon}?tab=figures` },
      { label: 'confirmation du retrait', path: `/cities/${city}/corrections/${cid}/withdraw` },
      { label: 'villes, formulaire refusé', path: '/cities?q=a' },
    ],
  };
}

async function setTheme(page: Page, theme: Theme): Promise<void> {
  await open(page, '/about');
  await chooseTheme(page, theme);
}

async function expectClean(page: Page, label: string): Promise<void> {
  expect(await seriousViolations(page), `${label} : violations serious ou critical`).toEqual([]);
}

for (const [n, theme] of [[1, 'light'], [2, 'dark']] as const) {
  test(`A${n}-01 axe-core, thème ${theme === 'light' ? 'clair' : 'sombre'} : chaque page de l'annexe A sans violation serious ou critical`, async ({ visitor, data }) => {
    const { v, pages } = await allPages(visitor, data, { colorScheme: theme });
    await setTheme(v.page, theme);
    const failures: string[] = [];
    for (const p of pages) {
      const status = (await v.page.goto(p.path))?.status();
      if (p.label !== 'villes, formulaire refusé') expect(status, p.path).toBe(200);
      await expect(v.page.locator('html')).toHaveAttribute('data-theme', theme);
      const found = await seriousViolations(v.page);
      if (found.length) failures.push(`${p.label} (${p.path}) : ${found.join(' ; ')}`);
    }
    expect(failures).toEqual([]);
  });

  test(`A${n}-02 axe-core, thème ${theme === 'light' ? 'clair' : 'sombre'}, à 375 px`, async ({ visitor, data }) => {
    const { v, pages } = await allPages(visitor, data, { colorScheme: theme, viewport: NARROW });
    await setTheme(v.page, theme);
    const failures: string[] = [];
    for (const p of pages) {
      await v.page.goto(p.path);
      const found = await seriousViolations(v.page);
      if (found.length) failures.push(`${p.label} (${p.path}) : ${found.join(' ; ')}`);
    }
    expect(failures).toEqual([]);
  });

  test(`A${n}-03 axe-core, thème ${theme === 'light' ? 'clair' : 'sombre'} : composants ouverts (menu, dialogue, liste de suggestions, tiroir, infobulle, notification)`, async ({ visitor, data }) => {
    const { v } = await allPages(visitor, data, { colorScheme: theme });
    const page = v.page;
    await setTheme(page, theme);
    // Menu d'export ouvert.
    await open(page, '/cities');
    await tid(page, 'export-button').click();
    await expect(tid(page, 'export-menu')).toBeVisible();
    await expectClean(page, 'menu d\'export ouvert');
    // Liste de suggestions ouverte.
    await open(page, '/');
    await tid(page, 'goto-input').click();
    await tid(page, 'goto-input').pressSequentially('sa', { delay: 60 });
    await expect(tid(page, 'goto-listbox')).toBeVisible();
    await page.keyboard.press('ArrowDown');
    await expectClean(page, 'suggestions ouvertes');
    // Dialogue de retrait ouvert, après une proposition (notification visible).
    const city = data.cases.propo[39];
    await open(page, `/cities/${city}?tab=corrections`);
    await tid(page, 'withdraw').first().click();
    await expect(tid(page, 'withdraw-dialog')).toBeVisible();
    await expectClean(page, 'dialogue de retrait ouvert');
    await page.keyboard.press('Escape');
    // Infobulle ouverte, s'il y a un nombre abrégé sur l'accueil.
    await open(page, '/');
    const abbr = tid(page, 'abbr-number').first();
    if (await abbr.isVisible().catch(() => false)) {
      await abbr.hover();
      await expectClean(page, 'infobulle ouverte');
    }
    // Tiroir ouvert, à 375 px.
    await page.setViewportSize(NARROW);
    await open(page, '/countries');
    await tid(page, 'nav-toggle').click();
    await expect(tid(page, 'nav-drawer')).toBeVisible();
    await expectClean(page, 'tiroir ouvert');
  });
}

test('A4-01 La langue de chaque page est le français (html lang="fr")', async ({ visitor, data }) => {
  const { request } = await visitor();
  for (const p of annexPages(data)) {
    const html = await (await raw(request, p.path)).text();
    const lang = /<html\b[^>]*\blang\s*=\s*["']?([A-Za-z-]+)/i.exec(html)?.[1] ?? '';
    expect(lang.toLowerCase(), p.label).toMatch(/^fr(-|$)/);
  }
});

test('A5-01 À 375 px, aucune page ne défile horizontalement (JavaScript actif et coupé)', async ({ visitor, data }) => {
  for (const javaScript of [true, false]) {
    const { v, pages } = await allPages(visitor, data, { viewport: NARROW, javaScript });
    const failures: string[] = [];
    for (const p of [...pages, { label: 'villes, 100 lignes triées par nom', path: '/cities?sort=-name&size=100' }, { label: 'grand pays', path: `/countries/${data.cases.big}` }]) {
      await v.page.goto(p.path);
      const w = await v.page.evaluate(() => ({ scroll: document.documentElement.scrollWidth, client: document.documentElement.clientWidth }));
      if (w.scroll > w.client) failures.push(`${p.label} (${p.path}) : largeur ${w.scroll} px pour ${w.client} px`);
    }
    expect(failures, `JavaScript ${javaScript ? 'actif' : 'coupé'}`).toEqual([]);
  }
});
