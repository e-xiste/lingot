import { test, expect } from '../lib/fixtures';
import { createToken } from '../lib/app';
import { Api, expectError, idsOf, type ApiNote, type ApiVersion } from '../lib/api';
import { BASE_URL, uid } from '../lib/env';

test('F10-01 GET /api/me rend le compte du jeton', async ({ account }) => {
  const a = await account({ email: `Moi.${uid()}@Example.test`, name: 'Moi Même' });
  const me = await a.api.me();
  expect({ email: me.email.toLowerCase(), name: me.name }).toEqual({ email: a.email.toLowerCase(), name: 'Moi Même' });
});

test('F10-02 Chaque jeton créé reste valable ; un jeton absent ou invalide répond 401 unauthorized', async ({ account }) => {
  const a = await account();
  const second = new Api(await createToken(a.page));
  const third = new Api(await createToken(a.page));
  for (const api of [a.api, second, third]) expect((await api.me()).email.toLowerCase()).toBe(a.email.toLowerCase());
  for (const [method, path] of [['GET', '/api/me'], ['GET', '/api/notebooks'], ['POST', '/api/notebooks'], ['GET', '/api/notes/1'], ['GET', '/api/search?q=ab'], ['GET', '/api/reminders']] as const) {
    const body = method === 'POST' ? { name: 'x' } : undefined;
    expectError(await new Api(null).call(method, path, body), 401, 'unauthorized', `sans jeton ${path}`);
    expectError(await new Api(`${a.api.token}x`).call(method, path, body), 401, 'unauthorized', `jeton altéré ${path}`);
  }
  expect(await a.api.notebooks()).toEqual([]);
});

test('F10-03 limit va de 1 à 100, 20 par défaut ; un limit ou un curseur mal formé répond 400 invalid', async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Limites');
  for (let i = 0; i < 25; i++) await a.api.createNote(nb.id, { title: `qzlim ${i}`, body: '', remind_on: '2030-01-01' });
  const n = await a.api.createNote(nb.id, { title: 'versions', body: '' });
  const lists = [`/api/notebooks/${nb.id}/notes`, '/api/search?q=qzlim', '/api/reminders', `/api/notes/${n.id}/versions`];
  for (const path of lists.slice(0, 3)) {
    expect((await a.api.list<ApiNote>(path)).rows, `${path} par défaut`).toHaveLength(20);
    expect((await a.api.list<ApiNote>(path, { limit: 1 })).rows).toHaveLength(1);
    expect((await a.api.list<ApiNote>(path, { limit: 100 })).rows.length).toBeGreaterThanOrEqual(25);
  }
  const sep = (p: string) => (p.includes('?') ? '&' : '?');
  for (const path of lists) {
    for (const limit of ['0', '101', '-1', 'abc', '1.5', '']) expectError(await a.api.call('GET', `${path}${sep(path)}limit=${limit}`), 400, 'invalid', `${path} limit=${limit}`);
    for (const cursor of ['!!!', '%00', '{"id":'].map(encodeURIComponent)) expectError(await a.api.call('GET', `${path}${sep(path)}cursor=${cursor}`), 400, 'invalid', `${path} cursor=${cursor}`);
  }
});

test("F10-04 next_cursor vaut null dès qu'il ne reste aucune ligne", async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Fin');
  const w = `qz${uid()}`;
  const notes: ApiNote[] = [];
  for (let i = 0; i < 6; i++) notes.push(await a.api.createNote(nb.id, { title: `${w} ${i}`, body: '', remind_on: '2031-01-01' }));
  for (let v = 2; v <= 6; v++) await a.api.putNote(notes[0].id, `${w} v${v}`, '', v - 1);
  for (const path of [`/api/notebooks/${nb.id}/notes`, `/api/search?q=${w}`, '/api/reminders', `/api/notes/${notes[0].id}/versions`]) {
    const all = await a.api.list<ApiNote>(path, { limit: 6 });
    expect({ n: all.rows.length, next: all.next_cursor }, path).toEqual({ n: 6, next: null });
    const pages = await a.api.all<ApiNote>(path, 3);
    expect(pages.map((p) => p.length), path).toEqual([3, 3]);
    const first = await a.api.list<ApiNote>(path, { limit: 5 });
    const rest = await a.api.list<ApiNote>(path, { limit: 5, cursor: first.next_cursor! });
    expect({ n: rest.rows.length, next: rest.next_cursor }, path).toEqual({ n: 1, next: null });
  }
});

test('F10-05 Les listes des carnets et des membres ne sont pas paginées : next_cursor toujours null', async ({ account }) => {
  const a = await account();
  for (let i = 0; i < 25; i++) await a.api.createNotebook(`c${String(i).padStart(2, '0')}`);
  const list = await a.api.must<{ rows: unknown[]; next_cursor: unknown }>(200, 'GET', '/api/notebooks');
  expect({ n: list.rows.length, next: list.next_cursor }).toEqual({ n: 25, next: null });
  const nb = (list.rows[0] as { id: number }).id;
  const members = await a.api.must<{ rows: unknown[]; next_cursor: unknown }>(200, 'GET', `/api/notebooks/${nb}/members`);
  expect({ n: members.rows.length, next: members.next_cursor }).toEqual({ n: 1, next: null });
});

test('F10-06 Créer une note avec ses champs facultatifs', async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Facultatifs');
  const n = await a.api.createNote(nb.id, { title: 'Tout', body: 'texte', pinned: true, remind_on: '2030-12-31', keywords: ['Équipe', 'réunion', 'équipe'] });
  expect(n).toMatchObject({ notebook_id: nb.id, pinned: true, remind_on: '2030-12-31', keywords: ['réunion', 'équipe'], version: 1, attachment_count: 0 });
  expect(await a.api.note(n.id)).toEqual(n);
  const plain = await a.api.createNote(nb.id, { title: 'Rien', body: '', remind_on: null });
  expect(plain).toMatchObject({ pinned: false, remind_on: null, keywords: [] });
  for (const [label, body] of [['date', { title: 'x', body: '', remind_on: '2030-02-31' }], ['épingle', { title: 'x', body: '', pinned: 'oui' }],
    ['mot-clé', { title: 'x', body: '', keywords: ['a b'] }], ['11 mots-clés', { title: 'x', body: '', keywords: Array.from({ length: 11 }, (_, i) => `m${i}`) }]] as const) {
    expectError(await a.api.call('POST', `/api/notebooks/${nb.id}/notes`, body), 400, 'invalid', label);
  }
  expect((await a.api.notebook(nb.id)).note_count).toBe(2);
});

test('F10-07 DELETE et restore sont appelés sans corps ni Content-Type', async ({ team }) => {
  const { nb, owner, reader } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'a', body: '' });
  await owner.api.putNote(n.id, 'b', '', 1);
  const raw = async (method: string, path: string) => {
    const res = await fetch(`${BASE_URL}${path}`, { method, headers: { Authorization: `Bearer ${owner.api.token}` } });
    return { status: res.status, text: await res.text() };
  };
  const r = await raw('POST', `/api/notes/${n.id}/versions/1/restore`);
  expect(r.status, r.text.slice(0, 200)).toBe(200);
  expect(JSON.parse(r.text)).toMatchObject({ title: 'a', version: 3 });
  expect((await raw('DELETE', `/api/notebooks/${nb.id}/members/${reader.id}`)).status).toBe(204);
  expect((await raw('DELETE', `/api/notes/${n.id}`)).status).toBe(204);
  expect((await raw('DELETE', `/api/notebooks/${nb.id}`)).status).toBe(204);
});

test('F10-08 Les listes de l\'API ont le même ordre que les pages et se parcourent en entier', async ({ imported, data }) => {
  const ana = await imported('ana');
  const nb = data.nb('grand');
  const expected = data.notesOf(nb).map((n) => n.id);
  for (const limit of [1, 7, 100]) expect(idsOf((await ana.api.all<ApiNote>(`/api/notebooks/${nb}/notes`, limit)).flat()), `limit ${limit}`).toEqual(expected);
  expect(idsOf((await ana.api.all<ApiNote>('/api/reminders', 13)).flat())).toEqual(data.remindersOf(ana.id).map((n) => n.id));
  expect(idsOf((await ana.api.all<ApiNote>(`/api/search?q=${data.cases.rare}`, 6)).flat())).toEqual(data.search(ana.id, data.cases.rare).map((n) => n.id));
  const v = await ana.api.all<ApiVersion>(`/api/notes/${expected[0]}/versions`, 1);
  expect(v.flat().map((x) => x.version)).toEqual([1]);
});

test('F10-09 Les réponses sont en JSON, erreurs comprises', async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('JSON');
  for (const [method, path, body] of [['GET', '/api/me'], ['GET', `/api/notebooks/${nb.id}`], ['GET', '/api/notebooks/999999999'], ['POST', '/api/notebooks', {}],
    ['GET', `/api/notebooks/${nb.id}/notes`]] as const) {
    const r = await a.api.call(method, path, body);
    expect(r.type, `${method} ${path}`).toMatch(/^application\/json/i);
    expect(r.json, `${method} ${path} : corps JSON`).toBeDefined();
  }
  const r = await new Api(null).call('GET', '/api/me');
  expect(r.type).toMatch(/^application\/json/i);
});

test("F10-10 Un carnet, un membre ou une note inexistant dans l'URL répond 404 not_found", async ({ team }) => {
  const { nb, owner } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'x', body: '' });
  for (const [method, path, body] of [
    ['GET', '/api/notebooks/999999999'], ['PATCH', '/api/notebooks/999999999', { name: 'x' }], ['DELETE', '/api/notebooks/999999999'],
    ['GET', '/api/notebooks/999999999/members'], ['POST', '/api/notebooks/999999999/members', { email: owner.email, role: 'reader' }],
    ['PATCH', `/api/notebooks/${nb.id}/members/999999999`, { role: 'reader' }], ['DELETE', `/api/notebooks/${nb.id}/members/999999999`],
    ['POST', '/api/notebooks/999999999/owner', { user_id: 1 }], ['GET', '/api/notebooks/999999999/notes'],
    ['PATCH', '/api/notes/999999999', { pinned: true }], ['GET', '/api/notes/999999999/versions'], ['POST', '/api/notes/999999999/versions/1/restore'],
    ['POST', `/api/notes/${n.id}/versions/2/restore`],
  ] as const) {
    expectError(await owner.api.call(method, path, body), 404, 'not_found', `${method} ${path}`);
  }
});
