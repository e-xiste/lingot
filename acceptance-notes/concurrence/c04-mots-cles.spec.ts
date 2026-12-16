import { test, expect, crowdNotebook } from '../lib/fixtures';
import { open, readKeywordFilters, setField, tid } from '../lib/app';
import { readForm, replayForm } from '../lib/forms';

test('C4-01 Dix mots-clés différents ajoutés en même temps à une note : tous y sont', async ({ team }) => {
  const t = await team();
  const n = await t.owner.api.createNote(t.nb.id, { title: 'Mots', body: '' });
  await open(t.editor.page, `/notes/${n.id}`);
  await setField(tid(t.editor.page, 'keyword-input'), 'x');
  const form = await readForm(tid(t.editor.page, 'keyword-submit'));
  const words = Array.from({ length: 10 }, (_, i) => `mot${i}`);
  const res = await Promise.all(words.map((w) => replayForm(t.editor.request, form, { values: { 'keyword-input': w } })));
  for (const r of res) expect(r.status()).toBeLessThan(500);
  expect((await t.owner.api.note(n.id)).keywords).toEqual(words);
  await open(t.owner.page, `/notebooks/${t.nb.id}`);
  expect((await readKeywordFilters(t.owner.page)).map((f) => [f.word, f.count])).toEqual(words.map((w) => [w, 1]));
});

test('C4-02 Le même mot-clé ajouté en même temps à N notes : son compteur vaut N', async ({ account, crowd }) => {
  const a = await account();
  const nb = await crowdNotebook(a.api, crowd);
  const notes = await Promise.all(crowd.map((_, i) => a.api.createNote(nb, { title: `n${i}`, body: '' })));
  await Promise.all(crowd.map((m, i) => m.api.patchNote(notes[i].id, { keywords: ['commun', `propre${i}`] })));
  await open(a.page, `/notebooks/${nb}`);
  const filters = await readKeywordFilters(a.page);
  expect(filters.find((f) => f.word === 'commun')?.count).toBe(crowd.length);
  expect(filters).toHaveLength(crowd.length + 1);
  expect(await a.api.notes(nb, '?keyword=commun')).toHaveLength(crowd.length);
});

test('C4-03 Le même mot-clé ajouté N fois en même temps à une note : il y est une fois', async ({ team }) => {
  const t = await team();
  const n = await t.owner.api.createNote(t.nb.id, { title: 'Doublons', body: '' });
  await open(t.editor.page, `/notes/${n.id}`);
  await setField(tid(t.editor.page, 'keyword-input'), 'Unique');
  const form = await readForm(tid(t.editor.page, 'keyword-submit'));
  await Promise.all(Array.from({ length: 12 }, (_, i) => replayForm(t.editor.request, form, { values: { 'keyword-input': i % 2 ? 'UNIQUE' : 'unique' } })));
  expect((await t.owner.api.note(n.id)).keywords).toEqual(['unique']);
  await open(t.owner.page, `/notebooks/${t.nb.id}`);
  expect((await readKeywordFilters(t.owner.page)).map((f) => [f.word, f.count])).toEqual([['unique', 1]]);
});
