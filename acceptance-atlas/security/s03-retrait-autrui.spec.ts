import { test, expect } from '../lib/fixtures';
import { correctionsAt, open, proposeOk, raw, tid, visit } from '../lib/app';
import { readForm, replayForm, retarget, withSecretsFrom } from '../lib/forms';
import { BASE_URL } from '../lib/env';

/**
 * S3 : seul le navigateur qui a fait une proposition peut la retirer. Un autre navigateur, même muni d'un jeton
 * valide pour lui, est refusé et rien n'est modifié.
 */

test('S3-01 Un autre navigateur qui rejoue le formulaire de retrait est refusé', async ({ visitor, data }) => {
  const id = data.cases.propo[20];
  const a = await visitor();
  const b = await visitor();
  const cid = await proposeOk(a.page, id, { value: 'De A' });
  const bcid = await proposeOk(b.page, id, { value: 'De B' });
  await open(a.page, `/cities/${id}/corrections/${cid}/withdraw`);
  const formA = await readForm(tid(a.page, 'withdraw-confirm'));
  await open(b.page, `/cities/${id}/corrections/${bcid}/withdraw`);
  const formB = await readForm(tid(b.page, 'withdraw-confirm'));
  // B envoie le formulaire de A, avec son propre jeton et ses propres cookies, depuis le site même.
  const res = await replayForm(b.request, withSecretsFrom(formA, formB));
  expect(res.status()).toBeLessThan(500);
  // B vise la proposition de A avec son propre formulaire.
  const res2 = await replayForm(b.request, retarget(formB, bcid, cid));
  expect(res2.status()).toBeLessThan(500);
  expect((await correctionsAt(a.page, id)).some((r) => r.id === cid), 'la proposition de A reste').toBe(true);
  expect((await correctionsAt(b.page, id)).some((r) => r.id === bcid), 'celle de B aussi').toBe(true);
});

test('S3-02 Un autre navigateur ne retire rien en ouvrant la page de confirmation', async ({ visitor, data }) => {
  const id = data.cases.propo[21];
  const a = await visitor();
  const b = await visitor();
  const cid = await proposeOk(a.page, id, { value: 'De A' });
  const status = await visit(b.page, `/cities/${id}/corrections/${cid}/withdraw`);
  expect(status).toBeLessThan(500);
  // Si la page montre un bouton de retrait à B, son envoi doit être refusé.
  if (status === 200 && (await tid(b.page, 'withdraw-confirm').count()) > 0) {
    const res = await replayForm(b.request, await readForm(tid(b.page, 'withdraw-confirm').first()));
    expect(res.status()).toBeLessThan(500);
  }
  expect((await correctionsAt(a.page, id)).some((r) => r.id === cid), 'la proposition de A reste').toBe(true);
});

test('S3-03 Une requête sans cookie ne retire rien', async ({ visitor, playwright, data }) => {
  const id = data.cases.propo[22];
  const a = await visitor();
  const cid = await proposeOk(a.page, id, { value: 'De A' });
  await open(a.page, `/cities/${id}/corrections/${cid}/withdraw`);
  const form = await readForm(tid(a.page, 'withdraw-confirm'));
  const bare = await playwright.request.newContext({ baseURL: BASE_URL });
  const res = await replayForm(bare, form);
  expect(res.status()).toBeLessThan(500);
  expect((await raw(bare, `/cities/${id}?tab=corrections`)).status()).toBe(200);
  await bare.dispose();
  expect((await correctionsAt(a.page, id)).some((r) => r.id === cid), 'la proposition reste').toBe(true);
});
