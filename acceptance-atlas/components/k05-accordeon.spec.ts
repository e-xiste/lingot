import type { Locator } from '@playwright/test';
import { test, expect } from '../lib/fixtures';
import { open, tid } from '../lib/app';

/** K5 : questions fréquentes, motif APG Accordion (bouton à aria-expanded, ou details/summary). JavaScript actif. */

async function kind(q: Locator): Promise<'summary' | 'button' | 'other'> {
  return q.evaluate((el) => {
    if (el.tagName === 'SUMMARY') return 'summary';
    const b = el.tagName === 'BUTTON' || el.getAttribute('role') === 'button' ? el : el.querySelector('button, [role="button"]');
    return b ? 'button' : 'other';
  });
}
const control = (q: Locator) => q.locator('xpath=self::button | self::*[@role="button"] | self::summary | .//button | .//*[@role="button"]').first();

test('K5-01 Chaque question est un summary, ou un bouton à aria-expanded et aria-controls vers sa réponse', async ({ visitor }) => {
  const { page } = await visitor({ javaScript: true });
  await open(page, '/about');
  const items = tid(page, 'faq-item');
  for (let i = 0; i < (await items.count()); i++) {
    const q = tid(items.nth(i), 'faq-question');
    const k = await kind(q);
    expect(k, `question ${i + 1} : summary ou bouton`).not.toBe('other');
    if (k === 'button') {
      const b = control(q);
      await expect(b, `question ${i + 1}`).toHaveAttribute('aria-expanded', 'false');
      const controls = (await b.getAttribute('aria-controls')) ?? '';
      const answerId = await tid(items.nth(i), 'faq-answer').evaluate((e) => e.id || e.closest('[id]')?.id || '');
      expect(answerId, `réponse ${i + 1} identifiée`).not.toBe('');
      expect(controls.split(/\s+/), `aria-controls de la question ${i + 1}`).toContain(answerId);
    }
  }
});

for (const key of ['Enter', 'Space']) {
  test(`K5-0${key === 'Enter' ? 2 : 3} ${key === 'Enter' ? 'Entrée' : 'Espace'} ouvre puis ferme chaque réponse`, async ({ visitor }) => {
    const { page } = await visitor({ javaScript: true });
    await open(page, '/about');
    const items = tid(page, 'faq-item');
    for (let i = 0; i < (await items.count()); i++) {
      const q = tid(items.nth(i), 'faq-question');
      const b = control(q);
      const answer = tid(items.nth(i), 'faq-answer');
      await b.focus();
      await page.keyboard.press(key);
      await expect(answer, `réponse ${i + 1} ouverte`).toBeVisible();
      if ((await kind(q)) === 'button') await expect(b).toHaveAttribute('aria-expanded', 'true');
      await page.keyboard.press(key);
      await expect(answer, `réponse ${i + 1} refermée`).toBeHidden();
      if ((await kind(q)) === 'button') await expect(b).toHaveAttribute('aria-expanded', 'false');
    }
  });
}
