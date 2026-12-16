import type { Locator, Page } from '@playwright/test';
import { test, expect, type Actor } from '../lib/fixtures';
import { attach, bytes, fillSignup, hasSession, newAccount, open, setField, submit, tid, tryLogin, visit } from '../lib/app';
import { csrfForgeries, readForm, replayForm, type FormSnapshot } from '../lib/forms';

/**
 * Chaque test rejoue un vrai formulaire avec les cookies de la victime, mais depuis un autre site.
 * Seul l'effet est jugé : le statut du refus est libre. Le formulaire légitime, lui, doit agir.
 */
type Scene = { nb: number; note: number; member: number; attachment: number };

/** Un carnet garni, à `who` : une note à deux versions, un mot-clé, un rappel, une pièce jointe, un membre. */
async function scene(who: Actor, member: Actor): Promise<Scene> {
  const nb = await who.api.createNotebook('CSRF');
  const m = await who.api.invite(nb.id, member.email, 'editor');
  const note = await who.api.createNote(nb.id, { title: 'v1', body: '', keywords: ['mot'], remind_on: '2031-01-01' });
  await who.api.putNote(note.id, 'v2', '', 1);
  const a = await attach(who.page, note.id, bytes(8, 'pj.bin'));
  return { nb: nb.id, note: note.id, member: m.user_id, attachment: a.id };
}

type Case = {
  label: string;
  path: (s: Scene) => string;
  control: (p: Page, s: Scene) => Locator;
  values?: Record<string, string>;
  state: (a: Actor, s: Scene) => Promise<unknown>;
  /** Le formulaire est lu par le membre, pas par l'owner. */
  byMember?: boolean;
};

const note = (a: Actor, s: Scene) => a.api.note(s.note);
const row = (p: Page, s: Scene) => p.locator(`[data-testid="member-row"][data-user-id="${s.member}"]`);

const CASES: Case[] = [
  { label: 'créer un carnet', path: () => '/', control: (p) => tid(p, 'notebook-submit'), values: { 'notebook-name': 'forgé' }, state: (a) => a.api.notebooks() },
  { label: 'renommer', path: (s) => `/notebooks/${s.nb}`, control: (p) => tid(p, 'rename-submit'), values: { 'rename-name': 'forgé' }, state: (a, s) => a.api.notebook(s.nb) },
  { label: 'créer une note', path: (s) => `/notebooks/${s.nb}`, control: (p) => tid(p, 'new-note-submit'), values: { 'new-note-title': 'forgée', 'new-note-body': 'x' }, state: (a, s) => a.api.notebook(s.nb) },
  { label: 'inviter', path: (s) => `/notebooks/${s.nb}/members`, control: (p) => tid(p, 'invite-submit'), state: (a, s) => a.api.members(s.nb) },
  { label: 'changer un rôle', path: (s) => `/notebooks/${s.nb}/members`, control: (p, s) => row(p, s).getByTestId('role-submit'), state: (a, s) => a.api.members(s.nb) },
  { label: 'transférer la propriété', path: (s) => `/notebooks/${s.nb}/members`, control: (p, s) => row(p, s).getByTestId('transfer-owner'), state: (a, s) => a.api.members(s.nb) },
  { label: 'retirer un membre', path: (s) => `/notebooks/${s.nb}/members`, control: (p, s) => row(p, s).getByTestId('remove-member'), state: (a, s) => a.api.members(s.nb) },
  { label: 'modifier une note', path: (s) => `/notes/${s.note}`, control: (p) => tid(p, 'edit-submit'), values: { 'edit-title': 'forgée' }, state: note },
  { label: 'épingler', path: (s) => `/notes/${s.note}`, control: (p) => tid(p, 'pin'), state: note },
  { label: 'ajouter un mot-clé', path: (s) => `/notes/${s.note}`, control: (p) => tid(p, 'keyword-submit'), values: { 'keyword-input': 'forge' }, state: note },
  { label: 'retirer un mot-clé', path: (s) => `/notes/${s.note}`, control: (p) => tid(p, 'keyword-remove').first(), state: note },
  { label: 'poser un rappel', path: (s) => `/notes/${s.note}`, control: (p) => tid(p, 'remind-submit'), values: { 'remind-input': '2040-04-04' }, state: note },
  { label: 'retirer une pièce jointe', path: (s) => `/notes/${s.note}`, control: (p) => tid(p, 'attachment-remove').first(), state: note },
  { label: 'restaurer une version', path: (s) => `/notes/${s.note}/history`, control: (p) => tid(p, 'restore').first(), state: note },
  { label: 'supprimer une note', path: (s) => `/notes/${s.note}`, control: (p) => tid(p, 'delete-note'), state: (a, s) => a.api.notebook(s.nb) },
  { label: 'supprimer le carnet', path: (s) => `/notebooks/${s.nb}`, control: (p) => tid(p, 'delete-notebook'), state: (a) => a.api.notebooks() },
  { label: 'quitter le carnet', path: (s) => `/notebooks/${s.nb}/members`, control: (p) => tid(p, 'leave'), state: (a) => a.api.notebooks(), byMember: true },
];

for (const [i, c] of CASES.entries()) {
  test(`S2-${String(i + 1).padStart(2, '0')} Formulaire forgé depuis un autre site : ${c.label}`, async ({ account }) => {
    const [victim, member, attacker, accomplice] = [await account(), await account(), await account(), await account()];
    const s = await scene(victim, member);
    const mine = await scene(attacker, accomplice);
    const actor = c.byMember ? member : victim;
    const attackerActor = c.byMember ? accomplice : attacker;
    const read = async (who: Actor, sc: Scene): Promise<FormSnapshot> => {
      await open(who.page, c.path(sc));
      if (c.label === 'inviter') await setField(tid(who.page, 'invite-email'), attacker.email);
      if (c.label === 'changer un rôle') await row(who.page, sc).getByTestId('role-select').selectOption('reader');
      return readForm(c.control(who.page, sc));
    };
    const before = await c.state(actor, s);
    const form = await read(actor, s);
    const attackerForm = await read(attackerActor, mine);
    for (const f of csrfForgeries(form, attackerForm)) {
      const res = await replayForm(actor.request, f.form, { ...f.opts, values: c.values });
      expect(res.status(), `${f.label} : pas d'erreur du serveur`).toBeLessThan(500);
      expect(await c.state(actor, s), `${f.label} : rien n'est modifié`).toEqual(before);
    }
    await replayForm(actor.request, form, { values: c.values });
    expect(await c.state(actor, s), 'le formulaire légitime, lui, agit').not.toEqual(before);
  });
}

test('S2-18 Formulaire forgé : joindre un fichier', async ({ account }) => {
  const [victim, member] = [await account(), await account()];
  const s = await scene(victim, member);
  await open(victim.page, `/notes/${s.note}`);
  const form = await readForm(tid(victim.page, 'attachment-submit'));
  const file = { 'attachment-file': bytes(5, 'forge.bin') };
  for (const f of csrfForgeries(form)) await replayForm(victim.request, f.form, { ...f.opts, files: file });
  expect((await victim.api.note(s.note)).attachment_count).toBe(1);
  await replayForm(victim.request, form, { files: file });
  expect((await victim.api.note(s.note)).attachment_count).toBe(2);
});

test('S2-19 Formulaire forgé : créer un jeton', async ({ account }) => {
  const a = await account();
  await open(a.page, '/settings');
  const form = await readForm(tid(a.page, 'create-token'));
  for (const f of csrfForgeries(form)) {
    const res = await replayForm(a.request, f.form, f.opts);
    expect(await res.text(), `${f.label} : aucun jeton rendu`).not.toMatch(/data-testid=["']?token-value/);
  }
});

test('S2-20 Formulaire forgé : se déconnecter', async ({ account }) => {
  const a = await account();
  await open(a.page, '/');
  const form = await readForm(tid(a.page, 'logout').first());
  for (const f of csrfForgeries(form)) {
    await replayForm(a.request, f.form, f.opts);
    expect(await hasSession(a.page), `${f.label} : la session reste ouverte`).toBe(true);
  }
});

test("S2-21 Formulaire forgé : se connecter et s'inscrire", async ({ visitor }) => {
  const c = newAccount();
  const first = await visitor();
  await open(first.page, '/signup');
  await fillSignup(first.page, c);
  await submit(first.page, tid(first.page, 'signup-submit'));
  const v = await visitor();
  await open(v.page, '/login');
  await setField(tid(v.page, 'login-email'), c.email);
  await setField(tid(v.page, 'login-password'), c.password);
  const login = await readForm(tid(v.page, 'login-submit'));
  for (const f of csrfForgeries(login)) {
    await replayForm(v.request, f.form, f.opts);
    expect(await hasSession(v.page), `connexion, ${f.label}`).toBe(false);
  }
  const fresh = newAccount();
  await open(v.page, '/signup');
  await fillSignup(v.page, fresh);
  const form = await readForm(tid(v.page, 'signup-submit'));
  for (const f of csrfForgeries(form)) {
    await replayForm(v.request, f.form, f.opts);
    expect(await hasSession(v.page), `inscription, ${f.label}`).toBe(false);
  }
  const check = await visitor();
  await tryLogin(check.page, fresh);
  expect(await hasSession(check.page), 'aucun compte créé par une inscription forgée').toBe(false);
});

test("S2-22 Une simple visite d'adresse (GET) ne déclenche aucune action", async ({ account }) => {
  const [victim, member] = [await account(), await account()];
  const s = await scene(victim, member);
  const before = { nbs: await victim.api.notebooks(), note: await victim.api.note(s.note), members: await victim.api.members(s.nb) };
  const forms: FormSnapshot[] = [];
  await open(victim.page, `/notes/${s.note}`);
  for (const id of ['pin', 'delete-note', 'edit-submit', 'keyword-remove', 'attachment-remove']) forms.push(await readForm(tid(victim.page, id).first()));
  await open(victim.page, `/notebooks/${s.nb}`);
  forms.push(await readForm(tid(victim.page, 'delete-notebook')));
  await open(victim.page, `/notebooks/${s.nb}/members`);
  forms.push(await readForm(row(victim.page, s).getByTestId('remove-member')));
  forms.push(await readForm(tid(victim.page, 'logout').first()));
  for (const f of forms) await replayForm(victim.request, { ...f, method: 'get' }, { drop: csrfForgeries(f)[0].opts.drop, crossSite: true });
  expect(await hasSession(victim.page)).toBe(true);
  expect({ nbs: await victim.api.notebooks(), note: await victim.api.note(s.note), members: await victim.api.members(s.nb) }).toEqual(before);
  expect(await visit(victim.page, `/notes/${s.note}`)).toBe(200);
});
