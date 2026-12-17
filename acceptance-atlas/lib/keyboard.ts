import { expect, type Locator, type Page } from '@playwright/test';

/** Le dialogue est-il modal au sens du contrat : aria-modal="true", ou élément dialog ouvert en modal ? */
export async function isModalDialog(loc: Locator): Promise<{ role: boolean; modal: boolean; name: string }> {
  return loc.evaluate((el) => {
    const role = el.getAttribute('role') === 'dialog' || el.getAttribute('role') === 'alertdialog' || el.tagName === 'DIALOG';
    let modal = el.getAttribute('aria-modal') === 'true';
    try { modal ||= el.tagName === 'DIALOG' && el.matches(':modal'); } catch {}
    const label = el.getAttribute('aria-label') ?? '';
    const by = (el.getAttribute('aria-labelledby') ?? '').split(/\s+/).filter(Boolean).map((id) => document.getElementById(id)?.textContent ?? '').join(' ');
    return { role, modal, name: (label || by).trim() };
  });
}

/** Le focus est-il dans l'élément `loc` (ou sur lui) ? */
export async function focusInside(page: Page, loc: Locator): Promise<boolean> {
  const h = await loc.elementHandle();
  if (!h) return false;
  return page.evaluate((el) => { const a = document.activeElement; return !!a && (a === el || el.contains(a)); }, h);
}

/** Vérifie que Tab et Maj+Tab gardent le focus dans `loc`, sur `n` pressions chacun. */
export async function expectFocusTrapped(page: Page, loc: Locator, n = 8): Promise<void> {
  for (const key of ['Tab', 'Shift+Tab']) {
    for (let i = 0; i < n; i++) {
      await page.keyboard.press(key);
      expect(await focusInside(page, loc), `${key} n° ${i + 1} : le focus reste dans le dialogue`).toBe(true);
    }
  }
}

/** Le focus est-il sur l'élément `loc` (ou dans lui) ? */
export async function expectFocusOn(page: Page, loc: Locator, label: string): Promise<void> {
  await expect.poll(() => focusInside(page, loc), { message: label, timeout: 3_000 }).toBe(true);
}

/** Élément actif désigné par aria-activedescendant de `input`, ou élément qui a le focus. */
export async function activeOption(page: Page, input: Locator): Promise<string | null> {
  return input.evaluate((el) => {
    const id = el.getAttribute('aria-activedescendant');
    const target = id ? document.getElementById(id) : document.activeElement;
    return target?.closest('[data-testid="goto-option"]')?.getAttribute('data-city-id') ?? null;
  });
}

type Look = { outline: string; shadow: string; border: string; bg: string; color: string; deco: string };

/**
 * Parcourt la page au clavier (Tab) et vérifie un indicateur de focus visible sur chaque élément atteint :
 * contour présent, ou différence visible (ombre, bordure, fond, couleur, soulignement) avec l'état sans focus.
 * Rend la liste des éléments fautifs.
 */
export async function focusWithoutIndicator(page: Page, maxSteps = 60): Promise<string[]> {
  await page.evaluate(() => { (document.activeElement as HTMLElement | null)?.blur(); window.scrollTo(0, 0); });
  const looks: { key: string; focused: Look }[] = [];
  const bad: string[] = [];
  const look = (i: number | null) => page.evaluate((idx) => {
    const el = (idx === null ? document.activeElement : document.querySelector(`[data-kfocus="${idx}"]`)) as HTMLElement | null;
    if (!el || el === document.body || el === document.documentElement) return null;
    const s = getComputedStyle(el);
    const visibleOutline = s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) > 0 && !/rgba\(.*,\s*0\)$/.test(s.outlineColor) && s.outlineColor !== 'transparent';
    return {
      look: { outline: visibleOutline ? `${s.outlineStyle} ${s.outlineWidth} ${s.outlineColor}` : '', shadow: s.boxShadow, border: `${s.borderColor} ${s.borderWidth} ${s.borderStyle}`, bg: s.backgroundColor, color: s.color, deco: s.textDecorationLine },
      key: `${el.tagName.toLowerCase()}${el.getAttribute('data-testid') ? `[data-testid=${el.getAttribute('data-testid')}]` : ''}${el.id ? `#${el.id}` : ''} « ${(el.textContent ?? el.getAttribute('aria-label') ?? '').trim().slice(0, 30)} »`,
    };
  }, i);
  for (let step = 0; step < maxSteps; step++) {
    await page.keyboard.press('Tab');
    const idx = await page.evaluate((n) => {
      const el = document.activeElement as HTMLElement | null;
      if (!el || el === document.body) return -1;
      if (el.dataset.kfocus !== undefined) return -2;
      el.dataset.kfocus = String(n);
      return n;
    }, looks.length);
    if (idx === -2 || idx === -1) break;
    const f = await look(null);
    if (!f) break;
    looks.push({ key: f.key, focused: f.look });
  }
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  for (const [i, l] of looks.entries()) {
    const u = await look(i);
    if (!u) continue;
    const f = l.focused;
    const differs = f.shadow !== u.look.shadow || f.border !== u.look.border || f.bg !== u.look.bg || f.color !== u.look.color || f.deco !== u.look.deco || (f.outline !== '' && f.outline !== u.look.outline);
    if (!f.outline && !differs) bad.push(l.key);
  }
  if (looks.length === 0) bad.push('aucun élément atteint au clavier');
  return bad;
}
