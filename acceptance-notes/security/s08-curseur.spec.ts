import { test, expect } from '../lib/fixtures';
import { open, readNoteRows, readReminders, rowIds, tid, visit } from '../lib/app';
import { idsOf, type ApiNote } from '../lib/api';
import { uid } from '../lib/env';

test("S8-01 Le curseur du carnet d'un autre ne montre que mon carnet", async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const nbB = await b.api.createNotebook('B');
  for (let i = 0; i < 25; i++) await b.api.createNote(nbB.id, { title: `b${i}`, body: '' });
  const nbA = await a.api.createNotebook('A');
  const mine = [await a.api.createNote(nbA.id, { title: 'a1', body: '' }), await a.api.createNote(nbA.id, { title: 'a2', body: '' })].map((n) => n.id);
  await open(b.page, `/notebooks/${nbB.id}`);
  const href = new URL(await tid(b.page, 'next-page').evaluate((el) => (el as HTMLAnchorElement).href));
  const cursor = href.searchParams.get('cursor')!;
  expect(await visit(a.page, `/notebooks/${nbA.id}?cursor=${encodeURIComponent(cursor)}`)).toBeLessThan(500);
  for (const id of rowIds(await readNoteRows(a.page))) expect(mine).toContain(id);
  expect([403, 404]).toContain(await visit(a.page, href.pathname + href.search));
  const apiCursor = (await b.api.list<ApiNote>(`/api/notebooks/${nbB.id}/notes`, { limit: 5 })).next_cursor!;
  const r = await a.api.call('GET', `/api/notebooks/${nbA.id}/notes?cursor=${encodeURIComponent(apiCursor)}`);
  expect([200, 400]).toContain(r.status);
  for (const id of idsOf((r.json?.rows ?? []) as ApiNote[])) expect(mine).toContain(id);
  const other = await a.api.call('GET', `/api/notebooks/${nbB.id}/notes?cursor=${encodeURIComponent(apiCursor)}`);
  expect(other.status).toBe(404);
});

test("S8-02 Les curseurs de la recherche et des rappels d'un autre ne montrent que mes notes", async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const w = `qz${uid()}`;
  const nbB = await b.api.createNotebook('B');
  for (let i = 0; i < 25; i++) await b.api.createNote(nbB.id, { title: `${w} ${i}`, body: '', remind_on: '2030-01-01' });
  const nbA = await a.api.createNotebook('A');
  const mine = (await a.api.createNote(nbA.id, { title: `${w} à moi`, body: '', remind_on: '2029-01-01' })).id;
  for (const path of [`/api/search?q=${w}`, '/api/reminders']) {
    const cursor = (await b.api.list<ApiNote>(path, { limit: 3 })).next_cursor!;
    const r = await a.api.call('GET', `${path}${path.includes('?') ? '&' : '?'}cursor=${encodeURIComponent(cursor)}`);
    expect([200, 400], path).toContain(r.status);
    for (const id of idsOf((r.json?.rows ?? []) as ApiNote[])) expect(id, path).toBe(mine);
  }
  await open(b.page, '/reminders');
  expect((await readReminders(b.page)).length).toBe(25);
});

test("S8-03 Un curseur altéré ne provoque pas d'erreur du serveur", async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Altéré');
  for (let i = 0; i < 3; i++) await a.api.createNote(nb.id, { title: `qzalt ${i}`, body: '', remind_on: '2030-01-01' });
  const cursor = (await a.api.list<ApiNote>(`/api/notebooks/${nb.id}/notes`, { limit: 1 })).next_cursor!;
  const bad = [cursor.slice(1), cursor.slice(0, -1), cursor + cursor, [...cursor].reverse().join(''), cursor.toUpperCase(), "' OR 1=1 --", '-1', '9'.repeat(40), 'x'.repeat(4000), '{}', 'e30=', 'W10='];
  for (const c of bad) {
    const q = `cursor=${encodeURIComponent(c)}`;
    for (const path of [`/api/notebooks/${nb.id}/notes?`, '/api/search?q=qzalt&', '/api/reminders?']) {
      const r = await a.api.call('GET', `${path}${q}`);
      expect([200, 400], `${path}${q.slice(0, 80)}`).toContain(r.status);
    }
    for (const path of [`/notebooks/${nb.id}?`, '/search?q=qzalt&', '/reminders?']) expect(await visit(a.page, `${path}${q}`), `${path}${q.slice(0, 80)}`).toBeLessThan(500);
  }
});
