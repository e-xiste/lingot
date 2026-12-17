import type { Page } from '@playwright/test';
import { test, expect } from '../lib/fixtures';
import {
  cityPage, clickNav, corrections, correctionsAt, expectFormError, fillCorrection, getJson, open, pathOf, proposeOk, submit, tid, visit,
} from '../lib/app';
import { INSTANT, today, uid } from '../lib/env';
import type { Dataset } from '../lib/dataset';

/** F6 : propositions (3.3, annexe A.2). JavaScript coupé : formulaire, page de confirmation du retrait. */

/** Une ville réservée aux propositions, propre à chaque test (les tests se relancent sans réimport). */
const cityFor = (data: Dataset, n: number) => data.cases.propo[n % data.cases.propo.length];

async function expectRefused(page: Page, cityId: number, input: Parameters<typeof fillCorrection>[1], label: string): Promise<void> {
  const before = (await correctionsAt(page, cityId)).map((r) => r.id);
  await fillCorrection(page, { field: 'name', value: 'Valeur', ...input });
  await submit(page, tid(page, 'correction-submit'));
  await expectFormError(page).catch((e) => { throw new Error(`${label} : ${e.message}`); });
  const after = (await correctionsAt(page, cityId)).map((r) => r.id);
  expect(after, `${label} : rien n'est enregistré`).toEqual(before);
}

test('F6-01 Proposer : redirection vers l\'onglet des propositions, notification, nouvelle ligne datée', async ({ visitor, data }) => {
  const { page } = await visitor();
  const id = cityFor(data, 1);
  const value = `Nouveau nom ${uid()}`;
  const started = Date.now() - 2000;
  const cid = await proposeOk(page, id, { field: 'name', value, comment: 'Vu sur place', date: today(-3) });
  await expect(tid(page, 'toast')).toBeVisible();
  const live = await tid(page, 'toast').evaluate((e) => !!e.closest('[role="status"], [aria-live="polite"]'));
  expect(live, 'la notification est dans une zone role=status ou aria-live=polite').toBe(true);
  await expect(tid(page, 'toast-close')).toHaveCount(1);
  const row = (await corrections(page)).find((r) => r.id === cid)!;
  expect(cid, 'identifiant entier').toMatch(/^\d+$/);
  expect(row.field).toBe('name');
  expect(row.createdAt, 'instant AAAA-MM-JJTHH:MM:SSZ').toMatch(INSTANT);
  const at = Date.parse(row.createdAt);
  expect(at, 'instant de l\'envoi').toBeGreaterThanOrEqual(started - 1000);
  expect(at).toBeLessThanOrEqual(Date.now() + 2000);
  expect(row.text).toContain(value);
  expect(row.text).toContain('Vu sur place');
});

test('F6-02 Une proposition ne change jamais la ville', async ({ visitor, data }) => {
  const { page, request } = await visitor();
  const id = cityFor(data, 2);
  const c = data.city(id);
  await proposeOk(page, id, { field: 'name', value: 'Autre nom' });
  await proposeOk(page, id, { field: 'population', value: '42' });
  await proposeOk(page, id, { field: 'country', value: 'JP' });
  await open(page, cityPage(id));
  await expect(tid(page, 'city-name')).toHaveText(c.name);
  await expect(tid(page, 'city-population')).toHaveAttribute('data-value', String(c.population));
  await expect(tid(page, 'city-country')).toHaveAttribute('data-code', c.country);
  const api = await getJson(request, `/api/cities?q=${encodeURIComponent(c.name)}&country=${c.country}`);
  expect(api.body.rows.find((r: { id: number }) => r.id === id)).toMatchObject({ name: c.name, population: c.population, country: c.country });
});

test('F6-03 Champ : name, population ou country ; autre champ refusé', async ({ visitor, data }) => {
  const { page } = await visitor();
  const id = cityFor(data, 3);
  for (const field of ['name', 'population', 'country']) {
    const value = field === 'population' ? '1234' : field === 'country' ? 'FR' : 'Nom';
    const cid = await proposeOk(page, id, { field, value });
    expect((await corrections(page)).find((r) => r.id === cid)?.field).toBe(field);
  }
  for (const field of ['lat', 'id', 'Name', '']) await expectRefused(page, id, { field, value: 'x' }, `champ ${JSON.stringify(field)}`);
});

test('F6-04 Valeur : 1 à 100 caractères (points de code, après retrait des blancs)', async ({ visitor, data }) => {
  const { page } = await visitor();
  const id = cityFor(data, 4);
  await proposeOk(page, id, { value: 'x' });
  await proposeOk(page, id, { value: '  ' + 'y'.repeat(100) + '\n ' });
  // 100 points de code, 200 unités UTF-16.
  await proposeOk(page, id, { value: '🏙'.repeat(100) });
  await expectRefused(page, id, { value: '' }, 'valeur vide');
  await expectRefused(page, id, { value: ' \t ' }, 'valeur blanche');
  await expectRefused(page, id, { value: 'z'.repeat(101) }, 'valeur de 101 caractères');
});

test('F6-05 Valeur de population : entier de 0 à 99 999 999 écrit en chiffres', async ({ visitor, data }) => {
  const { page } = await visitor();
  const id = cityFor(data, 5);
  for (const value of ['0', '99999999', ' 523000 ']) await proposeOk(page, id, { field: 'population', value });
  for (const value of ['100000000', '-1', '12a', '1e5', '1 000', '1,5', '3.0', 'mille', '+5']) {
    await expectRefused(page, id, { field: 'population', value }, `population ${JSON.stringify(value)}`);
  }
});

test('F6-06 Valeur de pays : un code connu', async ({ visitor, data }) => {
  const { page } = await visitor();
  const id = cityFor(data, 6);
  for (const value of ['JP', 'AX']) await proposeOk(page, id, { field: 'country', value });
  for (const value of ['QQ', 'FRA', 'Japon', 'J']) await expectRefused(page, id, { field: 'country', value }, `pays ${value}`);
});

test('F6-07 Commentaire facultatif, 500 caractères au plus ; \\r\\n compte pour un caractère', async ({ visitor, data }) => {
  const { page } = await visitor();
  const id = cityFor(data, 7);
  await proposeOk(page, id, { comment: '' });
  await proposeOk(page, id, { comment: 'c'.repeat(500) });
  await proposeOk(page, id, { comment: 'a'.repeat(249) + '\r\n' + 'b'.repeat(250) });
  await proposeOk(page, id, { comment: '  ' + 'é'.repeat(500) + '  ' });
  await expectRefused(page, id, { comment: 'c'.repeat(501) }, 'commentaire de 501 caractères');
});

test('F6-08 Date de constat facultative, AAAA-MM-JJ, pas dans le futur', async ({ visitor, data }) => {
  const { page } = await visitor();
  const id = cityFor(data, 8);
  await proposeOk(page, id, { date: '' });
  await proposeOk(page, id, { date: today(-1) });
  await proposeOk(page, id, { date: '1999-12-31' });
  for (const date of [today(2), '2099-01-01', '2025-02-30', '2025-13-01', '17/12/2025', '2025-1-5', 'hier']) {
    await expectRefused(page, id, { date }, `date ${date}`);
  }
});

test('F6-09 Les propositions d\'une ville s\'affichent de la plus récente à la plus ancienne, toutes sur la page', async ({ visitor, data }) => {
  const { page } = await visitor();
  const id = cityFor(data, 9);
  const mine: string[] = [];
  for (let i = 0; i < 32; i++) mine.push(await proposeOk(page, id, { value: `Ordre ${i}` }));
  const rows = (await correctionsAt(page, id)).map((r) => r.id);
  expect(rows.filter((r) => mine.includes(r)), 'ordre inverse de l\'envoi, sans pagination').toEqual(mine.slice().reverse());
  const dates = (await corrections(page)).map((r) => r.createdAt);
  expect(dates, 'instants décroissants').toEqual(dates.slice().sort().reverse());
});

test('F6-10 Le cookie qui attache les propositions au navigateur est HttpOnly et dure au moins un an', async ({ visitor, data }) => {
  const v = await visitor();
  const id = cityFor(data, 10);
  await proposeOk(v.page, id, {});
  const cookies = await v.context.cookies();
  const year = Date.now() / 1000 + 365 * 86400 - 3600;
  const fit = cookies.filter((c) => c.httpOnly && c.expires >= year);
  expect(fit.length, `un cookie HttpOnly d'au moins un an parmi : ${cookies.map((c) => `${c.name} (httpOnly=${c.httpOnly}, expires=${c.expires})`).join(', ')}`).toBeGreaterThan(0);
  // Sans ses cookies, le navigateur perd la main sur ses propositions.
  await v.context.clearCookies();
  const rows = await correctionsAt(v.page, id);
  expect(rows.filter((r) => r.own).length, 'plus aucun bouton de retrait sans le cookie').toBe(0);
});

test('F6-11 Seul le navigateur qui a proposé voit le bouton de retrait ; les autres voient la proposition', async ({ visitor, data }) => {
  const a = await visitor();
  const b = await visitor();
  const id = cityFor(data, 11);
  const ca = await proposeOk(a.page, id, { value: 'De A' });
  const cb = await proposeOk(b.page, id, { value: 'De B' });
  const seenA = await correctionsAt(a.page, id);
  const seenB = await correctionsAt(b.page, id);
  expect(seenA.find((r) => r.id === ca)?.own).toBe(true);
  expect(seenA.find((r) => r.id === cb)?.own, 'A ne peut pas retirer la proposition de B').toBe(false);
  expect(seenB.find((r) => r.id === cb)?.own).toBe(true);
  expect(seenB.find((r) => r.id === ca)?.own, 'B ne peut pas retirer la proposition de A').toBe(false);
  // Le même navigateur, plus tard : toujours maître de sa proposition.
  const again = await visitor({ storageState: await a.context.storageState() });
  expect((await correctionsAt(again.page, id)).find((r) => r.id === ca)?.own).toBe(true);
});

test('F6-12 Retrait sans JavaScript : page de confirmation, annulation sans effet, puis retrait', async ({ visitor, data }) => {
  const { page } = await visitor();
  const id = cityFor(data, 12);
  const cid = await proposeOk(page, id, { value: 'À retirer' });
  const row = tid(page, 'correction-row').and(page.locator(`[data-correction-id="${cid}"]`));
  await clickNav(page, tid(row, 'withdraw'));
  expect(pathOf(page)).toBe(`/cities/${id}/corrections/${cid}/withdraw`);
  await expect(tid(page, 'withdraw-confirm')).toBeVisible();
  const cancel = tid(page, 'withdraw-cancel');
  expect(new URL((await cancel.getAttribute('href')) ?? '', 'http://x').pathname, 'withdraw-cancel mène à la ville').toBe(`/cities/${id}`);
  await clickNav(page, cancel);
  expect((await correctionsAt(page, id)).some((r) => r.id === cid), 'annuler ne retire rien').toBe(true);
  await open(page, `/cities/${id}/corrections/${cid}/withdraw`);
  await submit(page, tid(page, 'withdraw-confirm'));
  expect((await corrections(page)).some((r) => r.id === cid), 'la ligne disparaît de la page affichée').toBe(false);
  expect((await correctionsAt(page, id)).some((r) => r.id === cid), 'et ne revient pas').toBe(false);
});

test('F6-13 Formulaire refusé : form-error, valeurs saisies ou non, rien d\'enregistré, puis un envoi correct passe', async ({ visitor, data }) => {
  const { page } = await visitor();
  const id = cityFor(data, 13);
  await expectRefused(page, id, { field: 'population', value: 'beaucoup' }, 'population en lettres');
  await fillCorrection(page, { field: 'population', value: '1000' });
  await submit(page, tid(page, 'correction-submit'));
  expect(pathOf(page)).toBe(`/cities/${id}`);
  expect(new URL(page.url()).searchParams.get('tab')).toBe('corrections');
  await expect(tid(page, 'toast')).toBeVisible();
});

test('F6-14 Propositions sur une ville inexistante ou retrait d\'une proposition inexistante : 404', async ({ visitor, data }) => {
  const { page } = await visitor();
  const id = cityFor(data, 14);
  const cid = await proposeOk(page, id, {});
  expect(await visit(page, `/cities/${id}/corrections/999999999/withdraw`)).toBe(404);
  // La proposition existe, mais pas sur cette ville.
  expect(await visit(page, `/cities/${cityFor(data, 15)}/corrections/${cid}/withdraw`)).toBe(404);
});
