import type { Page } from '@playwright/test';
import { test, expect, type Visitor, type VisitorOptions } from '../lib/fixtures';
import { corrections, correctionsAt, proposeOk, tid } from '../lib/app';
import { expectFocusOn, expectFocusTrapped, focusInside, isModalDialog } from '../lib/keyboard';
import type { Dataset } from '../lib/dataset';

/** K3 : confirmation du retrait, motif APG Dialog (Modal). JavaScript actif. */

const cityFor = (data: Dataset, n: number) => data.cases.propo[(20 + n) % data.cases.propo.length];
const rowOf = (page: Page, cid: string) => tid(page, 'correction-row').and(page.locator(`[data-correction-id="${cid}"]`));

/**
 * Un navigateur avec JavaScript, une proposition à lui (faite sans JavaScript, puis reprise avec ses cookies),
 * la page ouverte sur l'onglet des propositions.
 */
async function scene(visitor: (o?: VisitorOptions) => Promise<Visitor>, cityId: number) {
  const a = await visitor();
  const cid = await proposeOk(a.page, cityId, { value: `Dialogue ${Date.now()}` });
  const { page } = await visitor({ javaScript: true, storageState: await a.context.storageState() });
  await correctionsAt(page, cityId);
  return { page, cid };
}

test('K3-01 Le bouton de retrait ouvre un dialogue modal nommé, sans quitter la page ; le focus va dedans', async ({ visitor, data }) => {
  const { page, cid } = await scene(visitor, cityFor(data, 1));
  const url = page.url();
  await tid(rowOf(page, cid), 'withdraw').click();
  const dlg = tid(page, 'withdraw-dialog');
  await expect(dlg).toBeVisible();
  expect(page.url(), 'pas de navigation').toBe(url);
  const m = await isModalDialog(dlg);
  expect(m.role, 'role="dialog" ou élément dialog').toBe(true);
  expect(m.modal, 'aria-modal="true"').toBe(true);
  expect(m.name, 'dialogue nommé (aria-label ou aria-labelledby)').not.toBe('');
  await expect.poll(() => focusInside(page, dlg), { message: 'focus dans le dialogue' }).toBe(true);
  await expect(tid(dlg, 'withdraw-confirm')).toBeVisible();
  await expect(tid(dlg, 'withdraw-cancel')).toBeVisible();
});

test('K3-02 Tab et Maj+Tab restent dans le dialogue', async ({ visitor, data }) => {
  const { page, cid } = await scene(visitor, cityFor(data, 2));
  await tid(rowOf(page, cid), 'withdraw').click();
  const dlg = tid(page, 'withdraw-dialog');
  await expect(dlg).toBeVisible();
  await expectFocusTrapped(page, dlg);
});

test('K3-03 Échap ferme sans retirer et rend le focus au bouton qui l\'a ouvert', async ({ visitor, data }) => {
  const id = cityFor(data, 3);
  const { page, cid } = await scene(visitor, id);
  const opener = tid(rowOf(page, cid), 'withdraw');
  await opener.click();
  await expect(tid(page, 'withdraw-dialog')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(tid(page, 'withdraw-dialog')).toBeHidden();
  await expectFocusOn(page, opener, 'focus rendu au bouton de retrait');
  expect((await correctionsAt(page, id)).some((r) => r.id === cid), 'rien n\'est retiré').toBe(true);
});

test('K3-04 withdraw-cancel ferme sans retirer', async ({ visitor, data }) => {
  const id = cityFor(data, 4);
  const { page, cid } = await scene(visitor, id);
  await tid(rowOf(page, cid), 'withdraw').click();
  await tid(tid(page, 'withdraw-dialog'), 'withdraw-cancel').click();
  await expect(tid(page, 'withdraw-dialog')).toBeHidden();
  expect((await correctionsAt(page, id)).some((r) => r.id === cid), 'rien n\'est retiré').toBe(true);
});

test('K3-05 withdraw-confirm retire la proposition : la ligne disparaît', async ({ visitor, data }) => {
  const id = cityFor(data, 5);
  const { page, cid } = await scene(visitor, id);
  await tid(rowOf(page, cid), 'withdraw').click();
  await tid(tid(page, 'withdraw-dialog'), 'withdraw-confirm').click();
  await expect.poll(async () => (await corrections(page)).some((r) => r.id === cid), { message: 'la ligne disparaît', timeout: 10_000 }).toBe(false);
  expect((await correctionsAt(page, id)).some((r) => r.id === cid), 'et ne revient pas').toBe(false);
});
