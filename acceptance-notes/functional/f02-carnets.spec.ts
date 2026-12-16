import { test, expect } from '../lib/fixtures';
import {
  createNotebookByPage, expectFormError, expectHidden, expectPath, idIn, open, readNotebooks, setField, submit, tid,
} from '../lib/app';
import { expectError, idsOf } from '../lib/api';
import { INSTANT, cmpCodePoints, uid } from '../lib/env';

test('F2-01 Créer un carnet par la page mène au carnet, où je suis owner', async ({ account }) => {
  const a = await account();
  const id = await createNotebookByPage(a.page, 'Mon carnet');
  await expect(tid(a.page, 'notebook-title')).toHaveText('Mon carnet');
  await expect(tid(a.page, 'my-role')).toHaveAttribute('data-role', 'owner');
  const href = await tid(a.page, 'members-link').evaluate((el) => new URL((el as HTMLAnchorElement).href).pathname);
  expect(href).toBe(`/notebooks/${id}/members`);
  await open(a.page, '/');
  expect(await readNotebooks(a.page)).toEqual([{ id, role: 'owner', name: 'Mon carnet', href: `/notebooks/${id}`, count: 0 }]);
  const nb = await a.api.notebook(id);
  expect(nb).toMatchObject({ id, name: 'Mon carnet', role: 'owner', note_count: 0 });
  expect(nb.created_at).toMatch(INSTANT);
  expect(Math.abs(Date.parse(nb.created_at) - Date.now())).toBeLessThan(5 * 60_000);
});

test('F2-02 Le nom a de 1 à 80 caractères, en points de code, sans ses blancs de bord ; il peut se répéter', async ({ account }) => {
  const a = await account();
  for (const [label, name] of [['vide', ''], ['blancs', ' \t '], ['81 caractères', 'n'.repeat(81)], ['81 émojis', '📒'.repeat(81)]]) {
    await test.step(label, async () => {
      await open(a.page, '/');
      await setField(tid(a.page, 'notebook-name'), name);
      await submit(a.page, tid(a.page, 'notebook-submit'));
      await expectFormError(a.page);
    });
  }
  expect(await a.api.notebooks(), 'aucun carnet créé').toEqual([]);
  await createNotebookByPage(a.page, '📒'.repeat(80));
  await createNotebookByPage(a.page, '  Bords  ');
  await createNotebookByPage(a.page, 'Bords');
  expect((await a.api.notebooks()).map((n) => n.name)).toEqual(['Bords', 'Bords', '📒'.repeat(80)]);
});

test('F2-03 Mes carnets sont par ordre des points de code du nom, puis par identifiant', async ({ account }) => {
  const a = await account();
  const names = ['b', 'Zèbre', 'B', '_x', 'é', 'e', '1', '🗒', 'Ｚ', 'b', 'a b', 'ab'];
  const made: { id: number; name: string }[] = [];
  for (const name of names) made.push({ id: (await a.api.createNotebook(name)).id, name });
  const expected = made.slice().sort((x, y) => cmpCodePoints(x.name, y.name) || x.id - y.id);
  await open(a.page, '/');
  const rows = await readNotebooks(a.page);
  expect(rows.map((r) => [r.id, r.name])).toEqual(expected.map((x) => [x.id, x.name]));
  expect(idsOf(await a.api.notebooks())).toEqual(expected.map((x) => x.id));
});

test("F2-04 La liste d'un compte importé : ses carnets, son rôle et le nombre de notes", async ({ imported, data }) => {
  const ana = await imported('ana');
  const expected = data.notebooksOf(ana.id).map((n) => ({ id: n.id, role: n.role, name: n.name, href: `/notebooks/${n.id}`, count: n.count }));
  await open(ana.page, '/');
  expect(await readNotebooks(ana.page)).toEqual(expected);
  const api = await ana.api.notebooks();
  expect(api.map(({ id, role, name, note_count }) => ({ id, role, name, note_count }))).toEqual(
    expected.map(({ id, role, name, count }) => ({ id, role, name, note_count: count })),
  );
  for (const n of api) expect(n.created_at).toBe(data.notebooks[n.id - 1].createdAt);
  const seul = await imported('seul');
  await open(seul.page, '/');
  expect(await readNotebooks(seul.page)).toEqual([]);
});

test('F2-05 Le compteur de notes suit les créations et les suppressions', async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Compteur');
  const notes = [];
  for (let i = 0; i < 3; i++) notes.push(await a.api.createNote(nb.id, { title: `n${i}`, body: '' }));
  await a.api.deleteNote(notes[1].id);
  await open(a.page, '/');
  expect((await readNotebooks(a.page))[0].count).toBe(2);
  expect((await a.api.notebook(nb.id)).note_count).toBe(2);
});

test("F2-06 L'owner renomme le carnet par la page ; un nom refusé ne change rien", async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Avant');
  await open(a.page, `/notebooks/${nb.id}`);
  await setField(tid(a.page, 'rename-name'), '  Après  ');
  await submit(a.page, tid(a.page, 'rename-submit'));
  await open(a.page, `/notebooks/${nb.id}`);
  await expect(tid(a.page, 'notebook-title')).toHaveText('Après');
  for (const bad of ['', 'x'.repeat(81)]) {
    await open(a.page, `/notebooks/${nb.id}`);
    await setField(tid(a.page, 'rename-name'), bad);
    await submit(a.page, tid(a.page, 'rename-submit'));
    await expectFormError(a.page);
  }
  expect((await a.api.notebook(nb.id)).name).toBe('Après');
});

test("F2-07 Supprimer un carnet mène à l'accueil et efface ses notes, pour tous ses membres", async ({ team }) => {
  const { nb, owner, editor } = await team();
  const word = `qz${uid()}`;
  const note = await editor.api.createNote(nb.id, { title: `Disparaîtra ${word}`, body: 'texte', keywords: ['un'], remind_on: '2031-05-05' });
  await owner.api.restore(note.id, 1);
  await open(owner.page, `/notebooks/${nb.id}`);
  await submit(owner.page, tid(owner.page, 'delete-notebook'));
  await expectPath(owner.page, '/');
  expect(await readNotebooks(owner.page)).toEqual([]);
  for (const who of [owner, editor]) {
    await expectHidden(who.page, `/notebooks/${nb.id}`);
    await expectHidden(who.page, `/notes/${note.id}`);
    await expectHidden(who.page, `/notes/${note.id}/history`);
    expectError(await who.api.call('GET', `/api/notebooks/${nb.id}`), 404, 'not_found');
    expectError(await who.api.call('GET', `/api/notes/${note.id}`), 404, 'not_found');
    expect(await who.api.notebooks()).toEqual([]);
    expect(await who.api.search(word), 'la recherche ne la trouve plus').toEqual([]);
    expect(await who.api.reminders(), 'ses rappels ont disparu').toEqual([]);
  }
});

test("F2-08 API : créer, lire, renommer et supprimer un carnet", async ({ account }) => {
  const a = await account();
  const made = await a.api.createNotebook('  API  ');
  expect(made).toMatchObject({ name: 'API', role: 'owner', note_count: 0 });
  expect(await a.api.notebook(made.id)).toEqual(made);
  const renamed = await a.api.renameNotebook(made.id, 'Renommé');
  expect(renamed).toEqual({ ...made, name: 'Renommé' });
  const list = await a.api.must<{ rows: unknown[]; next_cursor: unknown }>(200, 'GET', '/api/notebooks');
  expect(list.next_cursor).toBeNull();
  expect(list.rows).toEqual([renamed]);
  const del = await a.api.call('DELETE', `/api/notebooks/${made.id}`);
  expect(del.status).toBe(204);
  expectError(await a.api.call('GET', `/api/notebooks/${made.id}`), 404, 'not_found');
  for (const body of [{}, { name: '' }, { name: 'x'.repeat(81) }, { name: 3 }, '{"name":']) {
    expectError(await a.api.call('POST', '/api/notebooks', body), 400, 'invalid', JSON.stringify(body));
  }
  expect(await a.api.notebooks()).toEqual([]);
});

test('F2-09 Chaque membre voit le carnet avec son propre rôle', async ({ team }) => {
  const { nb, owner, editor, reader } = await team();
  for (const [who, role] of [[owner, 'owner'], [editor, 'editor'], [reader, 'reader']] as const) {
    expect((await who.api.notebook(nb.id)).role).toBe(role);
    await open(who.page, '/');
    expect((await readNotebooks(who.page)).map((r) => [r.id, r.role])).toEqual([[nb.id, role]]);
    await open(who.page, `/notebooks/${nb.id}`);
    await expect(tid(who.page, 'my-role')).toHaveAttribute('data-role', role);
  }
});

test('F2-10 Le formulaire de création mène au carnet créé', async ({ account }) => {
  const a = await account();
  await open(a.page, '/');
  await setField(tid(a.page, 'notebook-name'), 'Redirection');
  await submit(a.page, tid(a.page, 'notebook-submit'));
  const id = idIn(a.page, '/notebooks/');
  expect((await a.api.notebook(id)).name).toBe('Redirection');
});
