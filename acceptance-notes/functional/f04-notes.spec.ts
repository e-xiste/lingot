import { test, expect } from '../lib/fixtures';
import {
  createNoteByPage, editByPage, expectFormError, expectHidden, expectPath, idIn, norm, oneLine, open, readDetail, readNoteRows, readNotebooks,
  rowIds, submit, tid, tryCreateNote, walk,
} from '../lib/app';
import { expectError, idsOf, type ApiNote } from '../lib/api';
import { INSTANT } from '../lib/env';

const recent = (iso: string) => Math.abs(Date.parse(iso) - Date.now()) < 5 * 60_000;

test('F4-01 Créer une note par la page mène à la note, version 1', async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Notes');
  const id = await createNoteByPage(a.page, nb.id, 'Ordre du jour', 'Point 1\nPoint 2');
  const d = await readDetail(a.page);
  expect(d).toMatchObject({ id, title: 'Ordre du jour', body: 'Point 1\nPoint 2', version: 1, author: a.email, pinned: 'false', keywords: [], attachments: [] });
  expect(d.remindOn ?? '').toBe('');
  expect(d.updatedAt).toMatch(INSTANT);
  expect(recent(d.updatedAt!)).toBe(true);
  expect(d.notebookHref).toBe(`/notebooks/${nb.id}`);
  expect(d.historyHref).toBe(`/notes/${id}/history`);
  const api = await a.api.note(id);
  expect(api).toMatchObject({
    id, notebook_id: nb.id, title: 'Ordre du jour', body: 'Point 1\nPoint 2', author: { email: a.email, name: a.name }, version: 1,
    pinned: false, remind_on: null, keywords: [], attachment_count: 0, updated_at: d.updatedAt,
  });
  expect(api.created_at).toBe(api.updated_at);
});

test('F4-02 Titre de 1 à 120 caractères, texte de 0 à 20 000, en points de code ; un refus ne crée rien', async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Bornes');
  for (const [label, title, body] of [['titre vide', '', 'x'], ['titre de blancs', ' \n\t ', 'x'], ['titre de 121', 't'.repeat(121), ''],
    ['titre de 121 émojis', '🚲'.repeat(121), ''], ['texte de 20 001', 'ok', 'é'.repeat(20_001)]]) {
    await test.step(label, async () => {
      await tryCreateNote(a.page, nb.id, title, body);
      await expectFormError(a.page);
    });
  }
  expect((await a.api.notebook(nb.id)).note_count).toBe(0);
  for (const [label, body] of [['titre vide', { title: '', body: '' }], ['titre trop long', { title: 'x'.repeat(121), body: '' }],
    ['texte trop long', { title: 'x', body: '🚲'.repeat(20_001) }], ['sans titre', { body: '' }], ['sans texte', { title: 'x' }],
    ['titre non textuel', { title: 4, body: '' }], ['JSON mal formé', '{"title": "x",']] as const) {
    expectError(await a.api.call('POST', `/api/notebooks/${nb.id}/notes`, body), 400, 'invalid', label);
  }
  expect((await a.api.notebook(nb.id)).note_count).toBe(0);
  const max = await createNoteByPage(a.page, nb.id, '🚲'.repeat(120), '🚲'.repeat(20_000));
  expect((await a.api.note(max.valueOf())).body).toBe('🚲'.repeat(20_000));
  const empty = await a.api.createNote(nb.id, { title: 'x', body: '' });
  expect(empty.body).toBe('');
});

test('F4-03 Titre et texte sans blancs de bord ; fins de ligne en \\n ; sauts de ligne intérieurs conservés', async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Blancs');
  const n = await a.api.createNote(nb.id, { title: '  \tTitre  ', body: '\r\n  ligne 1\r\nligne 2\rligne 3\n\n\nfin \t\n ' });
  expect(n.title).toBe('Titre');
  expect(n.body).toBe('ligne 1\nligne 2\nligne 3\n\n\nfin');
  const edited = await a.api.putNote(n.id, ' Nouveau ', ' a\r\nb ', 1);
  expect({ title: edited.title, body: edited.body }).toEqual({ title: 'Nouveau', body: 'a\nb' });
  await open(a.page, `/notes/${n.id}`);
  expect((await readDetail(a.page)).body).toBe('a\nb');
});

test('F4-04 Modifier par la page : champs remplis, version suivante ; une modification sans changement réussit sans version', async ({ team }) => {
  const { nb, owner, editor } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Titre', body: 'Texte\nsur deux lignes' });
  await open(editor.page, `/notes/${n.id}`);
  await expect(tid(editor.page, 'edit-title')).toHaveValue('Titre');
  expect(norm(await tid(editor.page, 'edit-body').inputValue())).toBe('Texte\nsur deux lignes');
  await editByPage(editor.page, n.id, 'Titre 2', 'Texte 2');
  await expectPath(editor.page, `/notes/${n.id}`);
  const d = await readDetail(editor.page);
  expect(d).toMatchObject({ title: 'Titre 2', body: 'Texte 2', version: 2, author: owner.email });
  const api = await owner.api.note(n.id);
  expect(api.updated_at >= n.updated_at && recent(api.updated_at)).toBe(true);
  expect(api.created_at).toBe(n.created_at);
  await editByPage(editor.page, n.id, 'Titre 2', 'Texte 2');
  await expectPath(editor.page, `/notes/${n.id}`);
  expect((await readDetail(editor.page)).version, 'sans changement : pas de version').toBe(2);
  const same = await owner.api.putNote(n.id, 'Titre 2', 'Texte 2', 2);
  expect(same).toMatchObject({ version: 2, updated_at: api.updated_at });
  expect(await owner.api.versions(n.id)).toHaveLength(2);
  const title = await owner.api.putNote(n.id, 'Titre 3', 'Texte 2', 2);
  expect(title.version, 'le titre seul change : nouvelle version').toBe(3);
  const body = await owner.api.putNote(n.id, 'Titre 3', 'Texte 3', 3);
  expect(body.version, 'le texte seul change : nouvelle version').toBe(4);
});

test('F4-05 Supprimer une note par la page mène au carnet ; la note et ses versions disparaissent', async ({ team }) => {
  const { nb, owner, editor } = await team();
  const keep = await owner.api.createNote(nb.id, { title: 'Reste', body: '' });
  const n = await owner.api.createNote(nb.id, { title: 'Part', body: 'v1', keywords: ['seul'] });
  await owner.api.putNote(n.id, 'Part', 'v2', 1);
  await open(editor.page, `/notes/${n.id}`);
  await submit(editor.page, tid(editor.page, 'delete-note'));
  await expectPath(editor.page, `/notebooks/${nb.id}`);
  expect(rowIds(await readNoteRows(editor.page))).toEqual([keep.id]);
  for (const path of [`/notes/${n.id}`, `/notes/${n.id}/history`, `/notes/${n.id}/versions/1`]) await expectHidden(owner.page, path);
  expectError(await owner.api.call('GET', `/api/notes/${n.id}`), 404, 'not_found');
  expectError(await owner.api.call('GET', `/api/notes/${n.id}/versions`), 404, 'not_found');
  expect((await owner.api.notebook(nb.id)).note_count).toBe(1);
  await open(owner.page, '/');
  expect((await readNotebooks(owner.page))[0].count).toBe(1);
  const r = await owner.api.call('DELETE', `/api/notes/${keep.id}`);
  expect(r.status).toBe(204);
  expect((await owner.api.notebook(nb.id)).note_count).toBe(0);
});

test("F4-06 Les notes d'un carnet importé : ordre, 20 par page, et lignes complètes", async ({ imported, data }) => {
  const ana = await imported('ana');
  const nb = data.nb('grand');
  const expected = data.notesOf(nb);
  const pages = await walk(ana.page, `/notebooks/${nb}`, readNoteRows);
  expect(pages.map((p) => p.length)).toEqual([20, 20, 20, 20, 20, 20, 20, 10]);
  const rows = pages.flat();
  expect(rowIds(rows)).toEqual(expected.map((n) => n.id));
  for (const [i, r] of rows.entries()) {
    const n = expected[i];
    expect(r, `note ${n.id}`).toEqual({ id: n.id, pinned: String(n.pinned), title: oneLine(n.title), href: `/notes/${n.id}`, updatedAt: n.updatedAt, keywords: n.keywords });
  }
  expect(idsOf(await ana.api.notes(nb))).toEqual(expected.map((n) => n.id));
});

test('F4-07 La pagination montre chaque note une fois, même si des notes sont créées entre deux pages', async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Pages');
  const made: number[] = [];
  for (let i = 0; i < 45; i++) made.push((await a.api.createNote(nb.id, { title: `n${i}`, body: '', pinned: i % 9 === 0 })).id);
  const pages = await walk(a.page, `/notebooks/${nb.id}`, readNoteRows, async (p) => {
    for (let i = 0; i < 3; i++) await a.api.createNote(nb.id, { title: `entre ${p}.${i}`, body: '', pinned: i === 0 });
  });
  const seen = rowIds(pages.flat());
  expect(new Set(seen).size, 'aucune note deux fois').toBe(seen.length);
  for (const id of made) expect(seen, `note ${id}`).toContain(id);
  const api = await a.api.all<ApiNote>(`/api/notebooks/${nb.id}/notes`, 7, async () => {
    await a.api.createNote(nb.id, { title: 'pendant', body: '' });
  });
  const apiSeen = idsOf(api.flat());
  expect(new Set(apiSeen).size).toBe(apiSeen.length);
  for (const id of made) expect(apiSeen).toContain(id);
});

test('F4-08 Un carnet de 20 notes tient sur une page ; un carnet vide ne montre rien', async ({ imported, data }) => {
  const ana = await imported('ana');
  await open(ana.page, `/notebooks/${data.nb('vingt')}`);
  expect(rowIds(await readNoteRows(ana.page))).toEqual(data.notesOf(data.nb('vingt')).map((n) => n.id));
  await expect(tid(ana.page, 'next-page')).toHaveCount(0);
  const r = await ana.api.list<ApiNote>(`/api/notebooks/${data.nb('vingt')}/notes`);
  expect({ n: r.rows.length, next: r.next_cursor }).toEqual({ n: 20, next: null });
  await open(ana.page, `/notebooks/${data.nb('vide')}`);
  expect(await readNoteRows(ana.page)).toEqual([]);
  await expect(tid(ana.page, 'next-page')).toHaveCount(0);
  expect(await ana.api.list(`/api/notebooks/${data.nb('vide')}/notes`)).toEqual({ rows: [], next_cursor: null });
});

test('F4-09 API : PUT exige titre, texte et version ; les erreurs ont leur code', async ({ team }) => {
  const { nb, owner } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'T', body: 'B' });
  for (const [label, body] of [['sans version', { title: 'x', body: 'y' }], ['sans titre', { body: 'y', version: 1 }], ['sans texte', { title: 'x', version: 1 }],
    ['version textuelle', { title: 'x', body: 'y', version: 'un' }], ['titre vide', { title: ' ', body: 'y', version: 1 }],
    ['texte trop long', { title: 'x', body: 'y'.repeat(20_001), version: 1 }]] as const) {
    expectError(await owner.api.call('PUT', `/api/notes/${n.id}`, body), 400, 'invalid', label);
  }
  expect(await owner.api.note(n.id)).toEqual(n);
  for (const [method, path] of [['GET', '/api/notes/999999999'], ['PUT', '/api/notes/999999999'], ['DELETE', '/api/notes/999999999'],
    ['GET', '/api/notebooks/999999999/notes'], ['POST', '/api/notebooks/999999999/notes']] as const) {
    const body = method === 'PUT' ? { title: 'x', body: 'y', version: 1 } : method === 'POST' ? { title: 'x', body: '' } : undefined;
    expectError(await owner.api.call(method, path, body), 404, 'not_found', `${method} ${path}`);
  }
});

test('F4-10 Les notes importées : champs du fichier, version 1, mots-clés en ordre', async ({ imported, data }) => {
  const ana = await imported('ana');
  const c = data.cases.notes;
  const sample = [c.balise, c.multiligne, c.vide, c.litteral, c.longue, c.dixMotsCles, ...data.notesOf(data.nb('grand')).slice(0, 3).map((n) => n.id)];
  for (const id of sample) {
    const n = data.note(id);
    const author = data.users[n.author - 1];
    expect(await ana.api.note(id), `note ${id}`).toMatchObject({
      id, notebook_id: n.notebook, title: n.title, body: n.body, author: { email: author.email.toLowerCase(), name: author.name }, version: 1,
      created_at: n.createdAt, updated_at: n.updatedAt, pinned: n.pinned, remind_on: n.remindOn, keywords: n.keywords, attachment_count: 0,
    });
    await open(ana.page, `/notes/${id}`);
    const d = await readDetail(ana.page);
    expect(d, `page de la note ${id}`).toMatchObject({
      id, title: oneLine(n.title), body: norm(n.body), version: 1, updatedAt: n.updatedAt, author: author.email.toLowerCase(),
      pinned: String(n.pinned), keywords: n.keywords, notebookHref: `/notebooks/${n.notebook}`,
    });
    expect(d.remindOn ?? '').toBe(n.remindOn ?? '');
  }
});

test('F4-11 Le texte garde ses sauts de ligne à l\'affichage', async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Lignes');
  const id = await createNoteByPage(a.page, nb.id, 'Liste', 'un\ndeux\n\ntrois');
  expect(idIn(a.page, '/notes/')).toBe(id);
  const text = await tid(a.page, 'note-body').innerText();
  expect(text.replace(/\r\n?/g, '\n').split('\n').map((l) => l.trim()).filter(Boolean)).toEqual(['un', 'deux', 'trois']);
});
