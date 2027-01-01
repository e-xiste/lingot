import { test, expect } from '../lib/fixtures';
import {
  addKeywordByPage, attach, bytes, clickOnNote, editByPage, expectFormError, expectHidden, expectPath, fillEdit, norm, open, readDetail,
  readVersions, remindByPage, submit, tid, walk,
} from '../lib/app';
import { expectError, type ApiVersion } from '../lib/api';
import { INSTANT } from '../lib/env';

test("F5-01 L'historique liste les versions de la plus récente à la plus ancienne, 20 par page", async ({ team }) => {
  const { nb, owner, editor } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'v1', body: 'texte 1' });
  for (let v = 2; v <= 25; v++) await (v % 2 ? owner : editor).api.putNote(n.id, `v${v}`, `texte ${v}`, v - 1);
  const pages = await walk(owner.page, `/notes/${n.id}/history`, readVersions);
  expect(pages.map((p) => p.length)).toEqual([20, 5]);
  const rows = pages.flat();
  expect(rows.map((r) => r.version)).toEqual(Array.from({ length: 25 }, (_, i) => 25 - i));
  for (const r of rows) {
    expect(r.author, `version ${r.version}`).toBe(r.version === 1 || r.version % 2 ? owner.email : editor.email);
    expect(r.createdAt).toMatch(INSTANT);
    expect(r.href).toBe(`/notes/${n.id}/versions/${r.version}`);
  }
  for (let i = 1; i < rows.length; i++) expect(rows[i - 1].createdAt! >= rows[i].createdAt!).toBe(true);
  const api = await owner.api.versions(n.id);
  expect(api.map((v) => [v.version, v.title, v.body, v.author.email, v.created_at])).toEqual(
    rows.map((r) => [r.version, `v${r.version}`, `texte ${r.version}`, r.author, r.createdAt]),
  );
  expect(api[0].created_at).toBe((await owner.api.note(n.id)).updated_at);
});

test("F5-02 Lire une ancienne version ; une version inexistante répond 404", async ({ team }) => {
  const { nb, owner, reader } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Premier titre', body: 'ligne a\nligne b' });
  await owner.api.putNote(n.id, 'Second titre', 'autre', 1);
  await open(reader.page, `/notes/${n.id}/versions/1`);
  await expect(tid(reader.page, 'version-title')).toHaveText('Premier titre');
  expect(norm(await tid(reader.page, 'version-body').innerText())).toBe('ligne a\nligne b');
  await open(reader.page, `/notes/${n.id}/versions/2`);
  await expect(tid(reader.page, 'version-title')).toHaveText('Second titre');
  for (const v of [0, 3, 999999]) await expectHidden(reader.page, `/notes/${n.id}/versions/${v}`);
  // Par un compte qui a le droit de restaurer : pour un reader, 403 (rôle) et 404 (version) s'appliquent tous deux, sans ordre au cahier.
  expectError(await owner.api.call('POST', `/api/notes/${n.id}/versions/3/restore`), 404, 'not_found');
});

test('F5-03 Restaurer une version par la page enregistre une nouvelle version ; restaurer la version courante ne fait rien', async ({ team }) => {
  const { nb, owner, editor } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'A', body: 'un' });
  await owner.api.putNote(n.id, 'B', 'deux', 1);
  await open(editor.page, `/notes/${n.id}/history`);
  const rows = await readVersions(editor.page);
  expect(rows.map((r) => [r.version, r.restore])).toEqual([[2, false], [1, true]]);
  await submit(editor.page, editor.page.locator('[data-testid="version-row"][data-version="1"]').getByTestId('restore'));
  await expectPath(editor.page, `/notes/${n.id}`);
  expect(await readDetail(editor.page)).toMatchObject({ title: 'A', body: 'un', version: 3 });
  const vs = await owner.api.versions(n.id);
  expect(vs.map((v) => [v.version, v.title, v.author.email])).toEqual([[3, 'A', editor.email], [2, 'B', owner.email], [1, 'A', owner.email]]);
  // La version 1 a le même contenu que la courante : rien n'est enregistré.
  const same = await owner.api.restore(n.id, 1);
  expect(same).toMatchObject({ version: 3, title: 'A' });
  const back = await owner.api.restore(n.id, 2);
  expect(back).toMatchObject({ version: 4, title: 'B', body: 'deux', author: { email: owner.email } });
});

test("F5-04 Une modification faite sur une version dépassée est refusée par la page, et rien n'est enregistré", async ({ team }) => {
  const { nb, owner, editor } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Base', body: 'base' });
  await fillEdit(editor.page, n.id, 'Par editor', 'texte editor');
  await editByPage(owner.page, n.id, 'Par owner', 'texte owner');
  await submit(editor.page, tid(editor.page, 'edit-submit'));
  await expectFormError(editor.page);
  const now = await owner.api.note(n.id);
  expect(now).toMatchObject({ title: 'Par owner', body: 'texte owner', version: 2 });
  expect(await owner.api.versions(n.id)).toHaveLength(2);
});

test("F5-05 API : une version dépassée répond 409 conflict, et rien n'est enregistré", async ({ team }) => {
  const { nb, owner, editor } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Base', body: 'base' });
  await editor.api.putNote(n.id, 'Editor', 'e', 1);
  for (const v of [1]) expectError(await owner.api.call('PUT', `/api/notes/${n.id}`, { title: 'Owner', body: 'o', version: v }), 409, 'conflict', `version ${v}`);
  // Le contrôle passe avant tout autre effet : même un contenu identique à la version courante est refusé.
  expectError(await owner.api.call('PUT', `/api/notes/${n.id}`, { title: 'Editor', body: 'e', version: 1 }), 409, 'conflict', 'contenu identique');
  expect(await owner.api.note(n.id)).toMatchObject({ title: 'Editor', version: 2 });
  expect((await owner.api.versions(n.id)).map((v) => v.version)).toEqual([2, 1]);
});

test("F5-06 Épingle, rappel, mots-clés et pièces jointes ne créent pas de version et ne changent pas la date", async ({ team }) => {
  const { nb, owner, editor } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Stable', body: 'texte' });
  await new Promise((r) => setTimeout(r, 1_100));
  await clickOnNote(editor.page, n.id, 'pin');
  await addKeywordByPage(editor.page, n.id, 'mot');
  await remindByPage(editor.page, n.id, '2031-05-06');
  await attach(editor.page, n.id, bytes(10, 'a.bin'));
  await owner.api.patchNote(n.id, { pinned: false, keywords: ['autre', 'mot'], remind_on: null });
  const after = await owner.api.note(n.id);
  expect(after).toMatchObject({ version: 1, updated_at: n.updated_at, keywords: ['autre', 'mot'], attachment_count: 1 });
  expect(await owner.api.versions(n.id)).toHaveLength(1);
  await open(owner.page, `/notes/${n.id}`);
  expect(await readDetail(owner.page)).toMatchObject({ version: 1, updatedAt: n.updated_at });
});

test("F5-07 L'auteur d'une version est celui qui l'a faite ; l'auteur de la note reste son créateur", async ({ team }) => {
  const { nb, owner, editor } = await team();
  const n = await editor.api.createNote(nb.id, { title: 'De editor', body: '' });
  await owner.api.putNote(n.id, 'Par owner', '', 1);
  expect((await editor.api.note(n.id)).author.email).toBe(editor.email);
  expect((await editor.api.versions(n.id)).map((v) => [v.version, v.author])).toEqual([
    [2, { email: owner.email, name: owner.name }], [1, { email: editor.email, name: editor.name }],
  ]);
  await open(editor.page, `/notes/${n.id}`);
  expect((await readDetail(editor.page)).author).toBe(editor.email);
});

test("F5-08 API : liste des versions paginée, et restauration appelée sans corps", async ({ team }) => {
  const { nb, owner } = await team();
  const n = await owner.api.createNote(nb.id, { title: 't1', body: '' });
  for (let v = 2; v <= 7; v++) await owner.api.putNote(n.id, `t${v}`, '', v - 1);
  const pages = await owner.api.all<ApiVersion>(`/api/notes/${n.id}/versions`, 3);
  expect(pages.map((p) => p.map((v) => v.version))).toEqual([[7, 6, 5], [4, 3, 2], [1]]);
  const first = await owner.api.list<ApiVersion>(`/api/notes/${n.id}/versions`);
  expect(first.next_cursor).toBeNull();
  expect(first.rows).toHaveLength(7);
  const r = await owner.api.call('POST', `/api/notes/${n.id}/versions/3/restore`);
  expect(r.status, r.text.slice(0, 200)).toBe(200);
  expect(r.json).toMatchObject({ id: n.id, title: 't3', version: 8 });
});

test('F5-09 Une note importée a une seule version : la version 1, de son auteur, à son instant de modification', async ({ imported, data }) => {
  const ana = await imported('ana');
  const n = data.notesOf(data.nb('grand'))[5];
  const author = data.users[n.author - 1];
  expect(await ana.api.versions(n.id)).toEqual([{ version: 1, title: n.title, body: n.body, author: { email: author.email.toLowerCase(), name: author.name }, created_at: n.updatedAt }]);
  await open(ana.page, `/notes/${n.id}/history`);
  expect(await readVersions(ana.page)).toEqual([{ version: 1, author: author.email.toLowerCase(), createdAt: n.updatedAt, href: `/notes/${n.id}/versions/1`, restore: false }]);
});

test("F5-10 Après restauration et modification, les anciennes versions restent lisibles", async ({ team }) => {
  const { nb, owner } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Original', body: 'o' });
  await owner.api.putNote(n.id, 'Changé', 'c', 1);
  await owner.api.restore(n.id, 1);
  await owner.api.putNote(n.id, 'Encore', 'e', 3);
  await open(owner.page, `/notes/${n.id}/versions/1`);
  await expect(tid(owner.page, 'version-title')).toHaveText('Original');
  await open(owner.page, `/notes/${n.id}/versions/3`);
  await expect(tid(owner.page, 'version-title')).toHaveText('Original');
});
