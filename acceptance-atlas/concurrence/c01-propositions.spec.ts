import { test, expect, type Visitor } from '../lib/fixtures';
import { cityPage, correctionsAt, open, proposeOk, tid } from '../lib/app';
import { readForm, replayForm, type FormSnapshot } from '../lib/forms';

/**
 * C1 à C3 : propositions et retraits simultanés. Les envois partent ensemble (formulaires réels rejoués par HTTP,
 * un formulaire lu par envoi, au cas où le jeton serait à usage unique) ; on juge ensuite la liste de la ville.
 */

/** Lit `n` formulaires de proposition de la ville dans le navigateur `v`. */
async function proposalForms(v: Visitor, cityId: number, n: number): Promise<FormSnapshot[]> {
  const out: FormSnapshot[] = [];
  for (let i = 0; i < n; i++) {
    await open(v.page, cityPage(cityId, 'corrections'));
    out.push(await readForm(tid(v.page, 'correction-submit')));
  }
  return out;
}

/** Huit navigateurs, chacun déjà connu de l'application par une première proposition. */
async function crowd(visitor: () => Promise<Visitor>, cityId: number, n = 8): Promise<{ v: Visitor; first: string }[]> {
  const out: { v: Visitor; first: string }[] = [];
  for (let i = 0; i < n; i++) {
    const v = await visitor();
    out.push({ v, first: await proposeOk(v.page, cityId, { value: `Amorce ${i}` }) });
  }
  return out;
}

test('C1-01 Quarante propositions simultanées de huit navigateurs : toutes enregistrées, identifiants distincts', async ({ visitor, data }) => {
  const id = data.cases.propo[25];
  const people = await crowd(visitor, id);
  const before = new Set((await correctionsAt(people[0].v.page, id)).map((r) => r.id));
  const jobs: { who: number; form: FormSnapshot; value: string }[] = [];
  for (const [w, p] of people.entries()) for (const [k, form] of (await proposalForms(p.v, id, 5)).entries()) jobs.push({ who: w, form, value: `Simultanée ${w}-${k}` });
  const res = await Promise.all(jobs.map((j) => replayForm(people[j.who].v.request, j.form, { values: { 'correction-value': j.value } })));
  for (const r of res) expect(r.status(), 'pas d\'erreur du serveur').toBeLessThan(500);
  const after = await correctionsAt(people[0].v.page, id);
  const added = after.filter((r) => !before.has(r.id));
  expect(added.length, 'aucune proposition perdue').toBe(40);
  expect(new Set(after.map((r) => r.id)).size, 'identifiants distincts').toBe(after.length);
  for (const r of added) expect(r.id, 'identifiant entier').toMatch(/^\d+$/);
  // Chaque navigateur peut retirer exactement ses propres propositions.
  for (const [w, p] of people.entries()) {
    const seen = await correctionsAt(p.v.page, id);
    const mine = seen.filter((r) => !before.has(r.id) && r.own).length;
    expect(mine, `navigateur ${w} : ses cinq propositions`).toBe(5);
    const texts = seen.filter((r) => !before.has(r.id) && r.own).map((r) => r.text);
    for (const t of texts) expect(t, `navigateur ${w}`).toContain(`Simultanée ${w}-`);
  }
});

test('C2-01 Vingt propositions simultanées du même navigateur : toutes à lui, toutes retirables', async ({ visitor, data }) => {
  const id = data.cases.propo[26];
  const [{ v }] = await crowd(visitor, id, 1);
  const before = new Set((await correctionsAt(v.page, id)).map((r) => r.id));
  const forms = await proposalForms(v, id, 20);
  const res = await Promise.all(forms.map((f, i) => replayForm(v.request, f, { values: { 'correction-value': `Rafale ${i}` } })));
  for (const r of res) expect(r.status()).toBeLessThan(500);
  const added = (await correctionsAt(v.page, id)).filter((r) => !before.has(r.id));
  expect(added.length, 'aucune proposition perdue').toBe(20);
  expect(new Set(added.map((r) => r.id)).size).toBe(20);
  expect(added.every((r) => r.own), 'toutes retirables par ce navigateur').toBe(true);
});

test('C3-01 Retraits et propositions simultanés : le compte final est exact', async ({ visitor, data }) => {
  const id = data.cases.propo[27];
  const people = await crowd(visitor, id, 4);
  // Chaque navigateur fait trois propositions de plus, puis en retire trois pendant que d'autres proposent.
  const owned: { who: number; cid: string }[] = [];
  for (const [w, p] of people.entries()) for (let k = 0; k < 3; k++) owned.push({ who: w, cid: await proposeOk(p.v.page, id, { value: `À retirer ${w}-${k}` }) });
  const before = await correctionsAt(people[0].v.page, id);
  const withdrawForms: { who: number; form: FormSnapshot; cid: string }[] = [];
  for (const o of owned) {
    await open(people[o.who].v.page, `/cities/${id}/corrections/${o.cid}/withdraw`);
    withdrawForms.push({ who: o.who, cid: o.cid, form: await readForm(tid(people[o.who].v.page, 'withdraw-confirm')) });
  }
  const proposals: { who: number; form: FormSnapshot }[] = [];
  for (const [w, p] of people.entries()) for (const form of await proposalForms(p.v, id, 3)) proposals.push({ who: w, form });
  const res = await Promise.all([
    ...withdrawForms.map((j) => replayForm(people[j.who].v.request, j.form)),
    ...proposals.map((j, i) => replayForm(people[j.who].v.request, j.form, { values: { 'correction-value': `Pendant ${i}` } })),
  ]);
  for (const r of res) expect(r.status()).toBeLessThan(500);
  const after = await correctionsAt(people[0].v.page, id);
  expect(after.length, 'compte final : avant − 12 retraits + 12 propositions').toBe(before.length);
  const ids = new Set(after.map((r) => r.id));
  for (const o of owned) expect(ids.has(o.cid), `proposition ${o.cid} retirée`).toBe(false);
  expect(ids.size).toBe(after.length);
});

test('C3-02 Propositions simultanées sur plusieurs villes : chaque ville reçoit les siennes', async ({ visitor, data }) => {
  const cities = data.cases.propo.slice(28, 32);
  const v = await visitor();
  await proposeOk(v.page, cities[0], { value: 'Amorce' });
  const before = new Map<number, number>();
  const jobs: { city: number; form: FormSnapshot }[] = [];
  for (const c of cities) {
    before.set(c, (await correctionsAt(v.page, c)).length);
    for (const form of await proposalForms(v, c, 6)) jobs.push({ city: c, form });
  }
  const res = await Promise.all(jobs.map((j) => replayForm(v.request, j.form, { values: { 'correction-value': `Ville ${j.city}` } })));
  for (const r of res) expect(r.status()).toBeLessThan(500);
  for (const c of cities) {
    const rows = await correctionsAt(v.page, c);
    expect(rows.length, `ville ${c}`).toBe(before.get(c)! + 6);
  }
});
