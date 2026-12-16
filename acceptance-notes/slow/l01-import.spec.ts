import { test, expect } from '../lib/fixtures';
import { attach, bytes, createToken, download, expectClosed, expectFormError, login, open, readNotebooks, tryLogin, visit } from '../lib/app';
import { Api, expectError } from '../lib/api';
import { LIVRAISON } from '../lib/env';
import { arreter, demarrer, importer } from '../lib/livraison';

test.skip(!LIVRAISON, "LIVRAISON absente : donner le dossier de la livraison pour les tests d'import");

test("L1-01 L'import vide tout : comptes, carnets, notes, fichiers joints, jetons et sessions, puis recharge le jeu", async ({ account, imported, visitor, data }) => {
  test.setTimeout(600_000);
  const a = await account();
  const nb = await a.api.createNotebook('Avant import');
  const n = await a.api.createNote(nb.id, { title: 'Avant', body: '' });
  const pj = await attach(a.page, n.id, bytes(500, 'avant.bin'));
  const ana = await imported('ana');
  const target = data.notesOf(data.nb('grand'))[0];
  await ana.api.putNote(target.id, 'Modifiée avant import', 'x', 1);
  await ana.api.createNote(data.nb('grand'), { title: 'Ajoutée avant import', body: '' });
  await arreter();
  await importer();
  await demarrer();
  expectError(await a.api.call('GET', '/api/me'), 401, 'unauthorized', 'ancien jeton');
  expectError(await ana.api.call('GET', '/api/me'), 401, 'unauthorized', "ancien jeton d'un compte importé");
  await expectClosed(a.page, '/');
  await expectClosed(ana.page, '/');
  const v = await visitor();
  await tryLogin(v.page, a);
  await expectFormError(v.page);
  const fresh = await visitor();
  await login(fresh.page, data.user('ana'));
  const api = new Api(await createToken(fresh.page));
  expect([403, 404], 'le fichier joint a disparu').toContain((await download(fresh.request, pj.href!)).status());
  expect([403, 404]).toContain(await visit(fresh.page, `/notebooks/${nb.id}`));
  expect(await api.note(target.id)).toMatchObject({ title: target.title, body: target.body, version: 1, updated_at: target.updatedAt });
  expect((await api.notebook(data.nb('grand'))).note_count).toBe(data.notesOf(data.nb('grand')).length);
  await open(fresh.page, '/');
  expect((await readNotebooks(fresh.page)).map((r) => [r.id, r.count])).toEqual(data.notebooksOf(data.user('ana').id).map((x) => [x.id, x.count]));
});

test('L1-02 Deux imports de suite donnent le même résultat ; les identifiants créés ensuite ne heurtent pas ceux du fichier', async ({ visitor, data }) => {
  test.setTimeout(600_000);
  await arreter();
  await importer();
  await importer();
  await demarrer();
  const v = await visitor();
  await login(v.page, data.user('casse'));
  const api = new Api(await createToken(v.page));
  expect((await api.notebooks()).map((n) => n.id)).toEqual(data.notebooksOf(data.user('casse').id).map((n) => n.id));
  const nb = await api.createNotebook('Après import');
  expect(nb.id).toBeGreaterThan(data.notebooks.length);
  const note = await api.createNote(nb.id, { title: 'Après', body: '' });
  expect(note.id).toBeGreaterThan(data.notes.length);
  expect((await api.versions(note.id)).map((x) => x.version)).toEqual([1]);
});
