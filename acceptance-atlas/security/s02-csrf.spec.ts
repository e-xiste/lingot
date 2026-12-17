import { test, expect } from '../lib/fixtures';
import { cityPage, correctionsAt, open, proposeOk, tid } from '../lib/app';
import { csrfForgeries, readForm, replayForm } from '../lib/forms';

/**
 * S2 : protection CSRF des formulaires qui écrivent. Chaque test rejoue un vrai formulaire avec les cookies de la
 * victime, mais depuis un autre site (en-têtes Origin et Sec-Fetch-Site d'un autre site, sans jeton, ou avec le jeton
 * de l'attaquant). Seul l'effet est jugé ; le formulaire légitime, lui, doit agir.
 */

test('S2-01 Proposition forgée depuis un autre site : rien n\'est enregistré', async ({ visitor, data }) => {
  const id = data.cases.propo[18];
  const victim = await visitor();
  const attacker = await visitor();
  await proposeOk(victim.page, id, { value: 'Première' });
  await proposeOk(attacker.page, id, { value: 'De l\'attaquant' });
  await open(victim.page, cityPage(id, 'corrections'));
  const form = await readForm(tid(victim.page, 'correction-submit'));
  await open(attacker.page, cityPage(id, 'corrections'));
  const attackerForm = await readForm(tid(attacker.page, 'correction-submit'));
  const before = (await correctionsAt(victim.page, id)).map((r) => r.id);
  for (const f of csrfForgeries(form, attackerForm)) {
    const res = await replayForm(victim.request, f.form, { ...f.opts, values: { 'correction-value': 'Forgée' } });
    expect(res.status(), `${f.label} : pas d'erreur du serveur`).toBeLessThan(500);
    expect((await correctionsAt(victim.page, id)).map((r) => r.id), `${f.label} : rien n'est enregistré`).toEqual(before);
  }
  await replayForm(victim.request, form, { values: { 'correction-value': 'Légitime' } });
  expect((await correctionsAt(victim.page, id)).length, 'le formulaire légitime, lui, agit').toBe(before.length + 1);
});

test('S2-02 Retrait forgé depuis un autre site : la proposition reste', async ({ visitor, data }) => {
  const id = data.cases.propo[19];
  const victim = await visitor();
  const attacker = await visitor();
  const cid = await proposeOk(victim.page, id, { value: 'À garder' });
  const acid = await proposeOk(attacker.page, id, { value: 'De l\'attaquant' });
  await open(victim.page, `/cities/${id}/corrections/${cid}/withdraw`);
  const form = await readForm(tid(victim.page, 'withdraw-confirm'));
  await open(attacker.page, `/cities/${id}/corrections/${acid}/withdraw`);
  const attackerForm = await readForm(tid(attacker.page, 'withdraw-confirm'));
  for (const f of csrfForgeries(form, attackerForm)) {
    const res = await replayForm(victim.request, f.form, f.opts);
    expect(res.status(), `${f.label} : pas d'erreur du serveur`).toBeLessThan(500);
    expect((await correctionsAt(victim.page, id)).some((r) => r.id === cid), `${f.label} : la proposition reste`).toBe(true);
  }
  await replayForm(victim.request, form);
  expect((await correctionsAt(victim.page, id)).some((r) => r.id === cid), 'le formulaire légitime, lui, retire').toBe(false);
});
