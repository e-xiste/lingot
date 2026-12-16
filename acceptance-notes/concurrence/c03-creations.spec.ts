import { test, expect, crowdNotebook } from '../lib/fixtures';
import { open, readNotebooks } from '../lib/app';
import { idsOf } from '../lib/api';

test('C3-01 N notes créées en même temps ajoutent exactement N au compteur', async ({ account, crowd }) => {
  const a = await account();
  const nb = await crowdNotebook(a.api, crowd);
  const made = await Promise.all(crowd.flatMap((m, i) => Array.from({ length: 5 }, (_, k) => m.api.call('POST', `/api/notebooks/${nb}/notes`, { title: `${i}.${k}`, body: '' }))));
  for (const r of made) expect(r.status, r.text.slice(0, 200)).toBe(201);
  const ids = made.map((r) => r.json.id as number);
  expect(new Set(ids).size, 'identifiants uniques').toBe(ids.length);
  expect((await a.api.notebook(nb)).note_count).toBe(crowd.length * 5);
  expect(idsOf(await a.api.notes(nb)).sort((x, y) => x - y)).toEqual(ids.slice().sort((x, y) => x - y));
  await open(a.page, '/');
  expect((await readNotebooks(a.page)).find((r) => r.id === nb)?.count).toBe(crowd.length * 5);
});

test('C3-02 Créations et suppressions mêlées : le compteur reste exact', async ({ account, crowd }) => {
  const a = await account();
  const nb = await crowdNotebook(a.api, crowd);
  const first = await Promise.all(Array.from({ length: 20 }, (_, i) => a.api.createNote(nb, { title: `a${i}`, body: '' })));
  await Promise.all([
    ...first.slice(0, 10).map((n, i) => crowd[i].api.call('DELETE', `/api/notes/${n.id}`)),
    ...crowd.map((m, i) => m.api.call('POST', `/api/notebooks/${nb}/notes`, { title: `b${i}`, body: '' })),
  ]);
  const expected = 20 - 10 + crowd.length;
  expect((await a.api.notebook(nb)).note_count).toBe(expected);
  expect(await a.api.notes(nb)).toHaveLength(expected);
});
