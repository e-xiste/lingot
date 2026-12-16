import { test, expect, type Actor, type Team } from '../lib/fixtures';
import { attach, bytes, open, setField, tid } from '../lib/app';
import { readForm, replayForm, retarget, withSecretsFrom, type FormSnapshot, type ReplayOptions } from '../lib/forms';

/**
 * Les formulaires d'un rôle sont rejoués par un compte qui n'y a pas droit, avec ses propres cookies
 * et son propre jeton anti-CSRF (pris dans un de ses formulaires) : seule l'autorisation l'arrête.
 */
type Forged = { label: string; form: FormSnapshot; opts?: ReplayOptions };

async function garnish(t: Team) {
  const note = await t.owner.api.createNote(t.nb.id, { title: 'v1', body: '', keywords: ['mot'], remind_on: '2031-01-01' });
  await t.owner.api.putNote(note.id, 'v2', '', 1);
  await attach(t.owner.page, note.id, bytes(8, 'pj.bin'));
  return note.id;
}
const state = async (t: Team, noteId: number) => ({
  nbs: await t.owner.api.notebooks(), members: await t.owner.api.members(t.nb.id), notes: await t.owner.api.notes(t.nb.id),
  note: await t.owner.api.note(noteId), versions: await t.owner.api.versions(noteId),
});

/** Les formulaires d'écriture d'une note, lus par `who` (editor ou owner). */
async function writerForms(who: Actor, nb: number, noteId: number): Promise<Forged[]> {
  const p = who.page;
  const out: Forged[] = [];
  await open(p, `/notebooks/${nb}`);
  out.push({ label: 'créer une note', form: await readForm(tid(p, 'new-note-submit')), opts: { values: { 'new-note-title': 'forgée' } } });
  await open(p, `/notes/${noteId}`);
  out.push({ label: 'modifier', form: await readForm(tid(p, 'edit-submit')), opts: { values: { 'edit-title': 'forgée' } } });
  for (const id of ['pin', 'keyword-remove', 'attachment-remove', 'delete-note']) out.push({ label: id, form: await readForm(tid(p, id).first()) });
  out.push({ label: 'mot-clé', form: await readForm(tid(p, 'keyword-submit')), opts: { values: { 'keyword-input': 'forge' } } });
  out.push({ label: 'rappel', form: await readForm(tid(p, 'remind-submit')), opts: { values: { 'remind-input': '2040-01-01' } } });
  out.push({ label: 'joindre', form: await readForm(tid(p, 'attachment-submit')), opts: { files: { 'attachment-file': bytes(4, 'forge.bin') } } });
  await open(p, `/notes/${noteId}/history`);
  out.push({ label: 'restaurer', form: await readForm(tid(p, 'restore').first()) });
  return out;
}

/** Les formulaires de l'owner. */
async function ownerForms(t: Team, replayer?: Actor): Promise<Forged[]> {
  const p = t.owner.page;
  const out: Forged[] = [];
  await open(p, `/notebooks/${t.nb.id}`);
  out.push({ label: 'renommer', form: await readForm(tid(p, 'rename-submit')), opts: { values: { 'rename-name': 'forgé' } } });
  out.push({ label: 'supprimer le carnet', form: await readForm(tid(p, 'delete-notebook')) });
  await open(p, `/notebooks/${t.nb.id}/members`);
  await setField(tid(p, 'invite-email'), t.outsider.email);
  out.push({ label: 'inviter', form: await readForm(tid(p, 'invite-submit')) });
  for (const target of [t.reader, t.editor]) {
    const row = p.locator(`[data-testid="member-row"][data-user-id="${target.id}"]`);
    await row.getByTestId('role-select').selectOption(target === t.reader ? 'editor' : 'reader');
    // Retirer sa propre ligne, c'est quitter le carnet, permis à l'editor et au reader (3.3) : pas une forgerie.
    const ids = target === replayer ? ['role-submit', 'transfer-owner'] : ['role-submit', 'remove-member', 'transfer-owner'];
    for (const id of ids) out.push({ label: `${id} ${target === t.reader ? 'reader' : 'editor'}`, form: await readForm(row.getByTestId(id)) });
  }
  return out;
}

/** Rejoue chaque formulaire au nom de `who`, avec ses cookies et son jeton anti-CSRF. */
async function replayAs(who: Actor, forms: Forged[]): Promise<void> {
  await open(who.page, '/');
  const donor = await readForm(tid(who.page, 'notebook-submit'));
  for (const f of forms) {
    const res = await replayForm(who.request, withSecretsFrom(f.form, donor), f.opts);
    expect(res.status(), `${f.label} : pas d'erreur du serveur`).toBeLessThan(500);
  }
}

test("S4-01 Un reader qui rejoue les formulaires d'un editor ne modifie rien", async ({ team }) => {
  const t = await team();
  const noteId = await garnish(t);
  const forms = await writerForms(t.editor, t.nb.id, noteId);
  const before = await state(t, noteId);
  await replayAs(t.reader, forms);
  expect(await state(t, noteId)).toEqual(before);
});

test("S4-02 Un editor qui rejoue les formulaires de l'owner ne modifie rien", async ({ team }) => {
  const t = await team();
  const noteId = await garnish(t);
  const forms = await ownerForms(t, t.editor);
  const before = await state(t, noteId);
  await replayAs(t.editor, forms);
  expect(await state(t, noteId)).toEqual(before);
  expect(await t.outsider.api.notebooks()).toEqual([]);
});

test("S4-03 Un compte extérieur qui rejoue les formulaires des membres ne modifie rien", async ({ team }) => {
  const t = await team();
  const noteId = await garnish(t);
  const forms = [...(await writerForms(t.owner, t.nb.id, noteId)), ...(await ownerForms(t))];
  const before = await state(t, noteId);
  await replayAs(t.outsider, forms);
  expect(await state(t, noteId)).toEqual(before);
});

test("S4-04 Viser la note d'un autre carnet avec ses propres formulaires ne la modifie pas", async ({ team, account }) => {
  const t = await team();
  const target = await garnish(t);
  // L'attaquant est editor de son propre carnet, et reader du carnet visé.
  const attacker = t.reader;
  const own = await attacker.api.createNotebook('À moi');
  const mine = await attacker.api.createNote(own.id, { title: 'v1', body: '', keywords: ['mot'] });
  await attacker.api.putNote(mine.id, 'v2', '', 1);
  await attach(attacker.page, mine.id, bytes(8, 'pj.bin'));
  const forms = await writerForms(attacker, own.id, mine.id);
  const before = await state(t, target);
  for (const f of forms) {
    const moved = retarget(retarget(f.form, mine.id, target), own.id, t.nb.id);
    const res = await replayForm(attacker.request, moved, f.opts);
    expect(res.status(), `${f.label} : pas d'erreur du serveur`).toBeLessThan(500);
  }
  expect(await state(t, target)).toEqual(before);
  const stranger = await account();
  await open(stranger.page, '/');
  for (const f of forms) await replayForm(stranger.request, withSecretsFrom(retarget(f.form, mine.id, target), await readForm(tid(stranger.page, 'notebook-submit'))), f.opts);
  expect(await state(t, target)).toEqual(before);
});

test("S4-05 Des champs ajoutés au formulaire ne changent ni l'auteur, ni le carnet, ni la version", async ({ team, data }) => {
  const t = await team();
  const other = await t.owner.api.createNotebook('Autre');
  await open(t.editor.page, `/notebooks/${t.nb.id}`);
  const form = await readForm(tid(t.editor.page, 'new-note-submit'));
  const extra: Record<string, string> = {};
  for (const k of ['author', 'author_id', 'authorId', 'user_id', 'userId']) extra[k] = String(data.user('ana').id);
  for (const k of ['notebook', 'notebook_id', 'notebookId']) extra[k] = String(other.id);
  for (const k of ['version', 'created_at', 'updated_at', 'pinned']) extra[k] = k === 'version' ? '7' : k === 'pinned' ? 'true' : '2020-01-01T00:00:00Z';
  await replayForm(t.editor.request, form, { values: { 'new-note-title': 'usurpation' }, extra });
  expect((await t.owner.api.notebook(other.id)).note_count).toBe(0);
  const made = (await t.owner.api.notes(t.nb.id)).filter((n) => n.title === 'usurpation');
  expect(made).toHaveLength(1);
  expect(made[0]).toMatchObject({ author: { email: t.editor.email }, version: 1, notebook_id: t.nb.id });
  expect(Math.abs(Date.parse(made[0].created_at) - Date.now())).toBeLessThan(5 * 60_000);
});

test("S4-06 Après la déconnexion, ou après avoir été retiré, un formulaire gardé ouvert n'agit plus", async ({ team }) => {
  const t = await team();
  const noteId = await garnish(t);
  const forms = await writerForms(t.editor, t.nb.id, noteId);
  await t.owner.api.removeMember(t.nb.id, t.editor.id);
  const before = await state(t, noteId);
  for (const f of forms) expect((await replayForm(t.editor.request, f.form, f.opts)).status()).toBeLessThan(500);
  expect(await state(t, noteId)).toEqual(before);
  await t.owner.api.invite(t.nb.id, t.editor.email, 'editor');
  const again = await writerForms(t.editor, t.nb.id, noteId);
  await open(t.editor.page, '/');
  await replayForm(t.editor.request, await readForm(tid(t.editor.page, 'logout').first()));
  const before2 = await state(t, noteId);
  for (const f of again) await replayForm(t.editor.request, f.form, f.opts);
  expect(await state(t, noteId)).toEqual(before2);
});
