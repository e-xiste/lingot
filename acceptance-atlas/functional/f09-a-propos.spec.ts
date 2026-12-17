import { test, expect } from '../lib/fixtures';
import { open, tid } from '../lib/app';

/** F9 : page À propos, questions fréquentes (annexe A). */

test('F9-01 Au moins cinq questions, chacune avec son contrôle et sa réponse', async ({ visitor }) => {
  const { page } = await visitor();
  await open(page, '/about');
  const items = tid(page, 'faq-item');
  expect(await items.count()).toBeGreaterThanOrEqual(5);
  for (let i = 0; i < (await items.count()); i++) {
    await expect(tid(items.nth(i), 'faq-question'), `question ${i + 1}`).toHaveCount(1);
    await expect(tid(items.nth(i), 'faq-question'), `question ${i + 1}`).toHaveText(/\S/);
    await expect(tid(items.nth(i), 'faq-answer'), `réponse ${i + 1}`).toHaveCount(1);
  }
});

test('F9-02 Les réponses sont masquées au départ', async ({ visitor }) => {
  for (const javaScript of [false, true]) {
    const { page } = await visitor({ javaScript });
    await open(page, '/about');
    const answers = tid(page, 'faq-answer');
    for (let i = 0; i < (await answers.count()); i++) await expect(answers.nth(i), `réponse ${i + 1}, JavaScript ${javaScript ? 'actif' : 'coupé'}`).toBeHidden();
  }
});
