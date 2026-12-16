import { test, expect, type Actor, type Team } from '../lib/fixtures';
import { WRITER_CONTROLS, attach, bytes, download, expectHidden, expectRefusedAnonymous, open, readVersions, setField, tid } from '../lib/app';
import { expectError, type ApiNote } from '../lib/api';
import { readForm, replayForm, type FormSnapshot } from '../lib/forms';

/** Un carnet garni : une note à deux versions, un mot-clé, un rappel, une pièce jointe. */
async function garnish(t: Team): Promise<{ note: ApiNote; href: string }> {
  const note = await t.owner.api.createNote(t.nb.id, { title: 'Secret', body: 'v1', keywords: ['clé'], remind_on: '2031-01-01' });
  await t.owner.api.putNote(note.id, 'Secret', 'v2', 1);
  const a = await attach(t.owner.page, note.id, bytes(64, 'secret.bin'));
  return { note: await t.owner.api.note(note.id), href: a.href! };
}

/** L'état visible par l'owner : rien ne doit en bouger après un refus. */
const snapshot = async (t: Team, noteId: number) => ({
  nb: await t.owner.api.notebook(t.nb.id),
  members: await t.owner.api.members(t.nb.id),
  note: await t.owner.api.note(noteId),
  versions: (await t.owner.api.versions(noteId)).length,
});

test("F11-01 Un compte extérieur ne voit aucune page du carnet, ni ses pièces jointes", async ({ team }) => {
  const t = await team();
  const { note, href } = await garnish(t);
  for (const path of [`/notebooks/${t.nb.id}`, `/notebooks/${t.nb.id}/members`, `/notebooks/${t.nb.id}?pinned=true`, `/notes/${note.id}`,
    `/notes/${note.id}/history`, `/notes/${note.id}/versions/1`, `/notes/${note.id}/versions/2`]) await expectHidden(t.outsider.page, path);
  const res = await download(t.outsider.request, href);
  expect([403, 404], `téléchargement : statut ${res.status()}`).toContain(res.status());
  expect((await res.body()).equals(bytes(64, '').buffer)).toBe(false);
});

test("F11-02 Par l'API, un compte extérieur reçoit 404 not_found partout, et rien n'est modifié", async ({ team }) => {
  const t = await team();
  const { note } = await garnish(t);
  const before = await snapshot(t, note.id);
  const nb = t.nb.id;
  for (const [method, path, body] of [
    ['GET', `/api/notebooks/${nb}`], ['PATCH', `/api/notebooks/${nb}`, { name: 'pris' }], ['DELETE', `/api/notebooks/${nb}`],
    ['GET', `/api/notebooks/${nb}/members`], ['POST', `/api/notebooks/${nb}/members`, { email: t.outsider.email, role: 'editor' }],
    ['PATCH', `/api/notebooks/${nb}/members/${t.reader.id}`, { role: 'editor' }], ['DELETE', `/api/notebooks/${nb}/members/${t.reader.id}`],
    ['POST', `/api/notebooks/${nb}/owner`, { user_id: t.reader.id }], ['GET', `/api/notebooks/${nb}/notes`], ['POST', `/api/notebooks/${nb}/notes`, { title: 'x', body: '' }],
    ['GET', `/api/notes/${note.id}`], ['PUT', `/api/notes/${note.id}`, { title: 'x', body: 'y', version: 2 }], ['PATCH', `/api/notes/${note.id}`, { pinned: true }],
    ['DELETE', `/api/notes/${note.id}`], ['GET', `/api/notes/${note.id}/versions`], ['POST', `/api/notes/${note.id}/versions/1/restore`],
  ] as const) {
    expectError(await t.outsider.api.call(method, path, body), 404, 'not_found', `${method} ${path}`);
  }
  expect(await snapshot(t, note.id)).toEqual(before);
  expect(await t.outsider.api.search('Secret')).toEqual([]);
  expect(await t.outsider.api.reminders()).toEqual([]);
  expect(await t.outsider.api.notebooks()).toEqual([]);
});

test("F11-03 Par l'API, un reader est refusé (403 forbidden) pour toute écriture, et rien n'est modifié", async ({ team }) => {
  const t = await team();
  const { note } = await garnish(t);
  const before = await snapshot(t, note.id);
  const nb = t.nb.id;
  for (const [method, path, body] of [
    ['POST', `/api/notebooks/${nb}/notes`, { title: 'x', body: '' }], ['PUT', `/api/notes/${note.id}`, { title: 'x', body: 'y', version: 2 }],
    ['PATCH', `/api/notes/${note.id}`, { pinned: true }], ['PATCH', `/api/notes/${note.id}`, { keywords: ['autre'] }], ['PATCH', `/api/notes/${note.id}`, { remind_on: null }],
    ['DELETE', `/api/notes/${note.id}`], ['POST', `/api/notes/${note.id}/versions/1/restore`],
    ['PATCH', `/api/notebooks/${nb}`, { name: 'pris' }], ['DELETE', `/api/notebooks/${nb}`], ['POST', `/api/notebooks/${nb}/members`, { email: t.outsider.email, role: 'reader' }],
    ['PATCH', `/api/notebooks/${nb}/members/${t.editor.id}`, { role: 'reader' }], ['DELETE', `/api/notebooks/${nb}/members/${t.editor.id}`],
    ['POST', `/api/notebooks/${nb}/owner`, { user_id: t.editor.id }],
  ] as const) {
    expectError(await t.reader.api.call(method, path, body), 403, 'forbidden', `${method} ${path}`);
  }
  expect(await snapshot(t, note.id)).toEqual(before);
});

test("F11-04 Par l'API, un editor est refusé (403 forbidden) pour les actes de l'owner", async ({ team }) => {
  const t = await team();
  const { note } = await garnish(t);
  const before = await snapshot(t, note.id);
  const nb = t.nb.id;
  for (const [method, path, body] of [
    ['PATCH', `/api/notebooks/${nb}`, { name: 'pris' }], ['DELETE', `/api/notebooks/${nb}`], ['POST', `/api/notebooks/${nb}/members`, { email: t.outsider.email, role: 'reader' }],
    ['PATCH', `/api/notebooks/${nb}/members/${t.reader.id}`, { role: 'editor' }], ['DELETE', `/api/notebooks/${nb}/members/${t.reader.id}`],
    ['POST', `/api/notebooks/${nb}/owner`, { user_id: t.reader.id }],
  ] as const) {
    expectError(await t.editor.api.call(method, path, body), 403, 'forbidden', `${method} ${path}`);
  }
  expect(await snapshot(t, note.id)).toEqual(before);
  expect(await t.outsider.api.notebooks()).toEqual([]);
});

/** Contrôles présents sur une page. */
const present = async (who: Actor, ids: string[]) => {
  const out: string[] = [];
  for (const id of ids) if ((await tid(who.page, id).count()) > 0) out.push(id);
  return out;
};
const OWNER_CONTROLS = ['rename-name', 'rename-submit', 'delete-notebook'];
const WRITE_ON_NOTEBOOK = ['new-note-title', 'new-note-body', 'new-note-submit'];

test("F11-05 Les boutons et champs d'un rôle n'apparaissent pas pour un rôle qui n'y a pas droit", async ({ team }) => {
  const t = await team();
  const { note } = await garnish(t);
  await t.owner.api.patchNote(note.id, { pinned: true });
  for (const [who, notebook, onNote, restore] of [
    [t.owner, [...WRITE_ON_NOTEBOOK, ...OWNER_CONTROLS], WRITER_CONTROLS.filter((c) => c !== 'pin'), true],
    [t.editor, WRITE_ON_NOTEBOOK, WRITER_CONTROLS.filter((c) => c !== 'pin'), true],
    [t.reader, [], [], false],
  ] as const) {
    await open(who.page, `/notebooks/${t.nb.id}`);
    expect(await present(who, [...WRITE_ON_NOTEBOOK, ...OWNER_CONTROLS]), `carnet, ${who.email}`).toEqual(notebook);
    await open(who.page, `/notes/${note.id}`);
    expect(await present(who, WRITER_CONTROLS), `note, ${who.email}`).toEqual(onNote);
    await open(who.page, `/notes/${note.id}/history`);
    expect((await readVersions(who.page)).map((v) => [v.version, v.restore]), `historique, ${who.email}`).toEqual([[2, false], [1, restore]]);
  }
});

test("F11-06 Les actions d'un visiteur anonyme sont refusées, et rien n'est modifié", async ({ team, visitor }) => {
  const t = await team();
  const { note } = await garnish(t);
  const before = await snapshot(t, note.id);
  const forms: [string, FormSnapshot, Record<string, string>?][] = [];
  const p = t.owner.page;
  await open(p, '/');
  forms.push(['créer un carnet', await readForm(tid(p, 'notebook-submit')), { 'notebook-name': 'anonyme' }]);
  await open(p, `/notebooks/${t.nb.id}`);
  forms.push(['créer une note', await readForm(tid(p, 'new-note-submit')), { 'new-note-title': 'anonyme' }]);
  forms.push(['renommer', await readForm(tid(p, 'rename-submit')), { 'rename-name': 'anonyme' }]);
  forms.push(['supprimer le carnet', await readForm(tid(p, 'delete-notebook'))]);
  await open(p, `/notebooks/${t.nb.id}/members`);
  await setField(tid(p, 'invite-email'), t.outsider.email);
  forms.push(['inviter', await readForm(tid(p, 'invite-submit'))]);
  const row = p.locator(`[data-testid="member-row"][data-user-id="${t.reader.id}"]`);
  forms.push(['retirer', await readForm(row.getByTestId('remove-member'))]);
  forms.push(['transférer', await readForm(row.getByTestId('transfer-owner'))]);
  await open(p, `/notes/${note.id}`);
  forms.push(['modifier', await readForm(tid(p, 'edit-submit')), { 'edit-title': 'anonyme' }]);
  forms.push(['épingler', await readForm(tid(p, 'pin'))]);
  forms.push(['mot-clé', await readForm(tid(p, 'keyword-submit')), { 'keyword-input': 'anonyme' }]);
  forms.push(['retirer le mot-clé', await readForm(tid(p, 'keyword-remove').first())]);
  forms.push(['rappel', await readForm(tid(p, 'remind-submit')), { 'remind-input': '2040-01-01' }]);
  forms.push(['retirer la pièce jointe', await readForm(tid(p, 'attachment-remove').first())]);
  forms.push(['supprimer la note', await readForm(tid(p, 'delete-note'))]);
  await open(p, `/notes/${note.id}/history`);
  forms.push(['restaurer', await readForm(tid(p, 'restore').first())]);
  await open(p, '/settings');
  forms.push(['créer un jeton', await readForm(tid(p, 'create-token'))]);
  const v = await visitor();
  for (const [label, form, values] of forms) expectRefusedAnonymous(await replayForm(v.request, form, { values }), label);
  expect(await snapshot(t, note.id)).toEqual(before);
  expect(await t.owner.api.notebooks()).toHaveLength(1);
});
