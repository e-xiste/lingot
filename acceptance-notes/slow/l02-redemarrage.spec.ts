import { test, expect } from '../lib/fixtures';
import { attach, bytes, createToken, download, login, open, readDetail } from '../lib/app';
import { Api } from '../lib/api';
import { LIVRAISON } from '../lib/env';
import { arreter, demarrer } from '../lib/livraison';

test.skip(!LIVRAISON, 'LIVRAISON absente : donner le dossier de la livraison pour les tests de redémarrage');

test('L2-01 Comptes, carnets, membres, notes, versions, mots-clés, rappels et fichiers joints survivent à un redémarrage', async ({ team, visitor }) => {
  test.setTimeout(600_000);
  const t = await team();
  const n = await t.editor.api.createNote(t.nb.id, { title: 'v1', body: 'un', pinned: true, remind_on: '2031-02-03', keywords: ['durable', 'été'] });
  await t.owner.api.putNote(n.id, 'v2', 'deux', 1);
  const file = bytes(300_000, 'durable.bin', 5);
  const pj = await attach(t.owner.page, n.id, file);
  await t.owner.api.renameNotebook(t.nb.id, 'Renommé');
  await t.owner.api.setRole(t.nb.id, t.reader.id, 'editor');
  const before = { nb: await t.owner.api.notebook(t.nb.id), members: await t.owner.api.members(t.nb.id), note: await t.owner.api.note(n.id), versions: await t.owner.api.versions(n.id) };
  await arreter();
  await demarrer();
  const v = await visitor();
  await login(v.page, t.owner);
  const api = new Api(await createToken(v.page));
  expect({ nb: await api.notebook(t.nb.id), members: await api.members(t.nb.id), note: await api.note(n.id), versions: await api.versions(n.id) }).toEqual(before);
  const res = await download(v.request, pj.href!);
  expect(res.status()).toBe(200);
  expect((await res.body()).equals(file.buffer)).toBe(true);
  await open(v.page, `/notes/${n.id}`);
  expect(await readDetail(v.page)).toMatchObject({ title: 'v2', version: 2, pinned: 'true', remindOn: '2031-02-03', keywords: ['durable', 'été'] });
  const next = await api.createNote(t.nb.id, { title: 'après', body: '' });
  expect(next.id, "un identifiant neuf, pas celui d'une note existante").toBeGreaterThan(n.id);
  expect((await api.notebook(t.nb.id)).note_count).toBe(2);
  const v2 = await visitor();
  await login(v2.page, t.reader);
  expect((await new Api(await createToken(v2.page)).notebook(t.nb.id)).role).toBe('editor');
});
