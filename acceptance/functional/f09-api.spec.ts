import { test, expect } from '../lib/fixtures';
import {
  Api, DENIED, addTag, contractOrder, createList, createToken, expectApiError, label, listPage, share,
  toggleTask, type ApiTask,
} from '../lib/app';
import { day } from '../lib/env';

const keys = (o: object) => Object.keys(o).sort();
const isJson = (res: { headers(): Record<string, string> }) => (res.headers()['content-type'] ?? '').includes('application/json');

test('F9 création du jeton', async ({ actor, request }) => {
  const user = await actor();
  const token = await createToken(user.page);
  const res = await new Api(request, token).lists();
  expect(res.status()).toBe(200);
  expect(await res.json()).toEqual({ rows: [], next_cursor: null });
});

test('F9 GET /api/lists : forme exacte, rôles, tri par nom', async ({ actor }) => {
  const me = await actor();
  const friend = await actor('ami');
  const stem = label('api');
  const c = await createList(me.page, `${stem}-c`);
  const a = await createList(me.page, `${stem}-a`);
  const b = await createList(friend.page, `${stem}-b`);
  const d = await createList(friend.page, `${stem}-d`);
  await share(friend.page, b, me.email, 'read');
  await share(friend.page, d, me.email, 'write');

  const res = await (await me.api()).lists();
  expect(res.status()).toBe(200);
  expect(isJson(res), 'Content-Type application/json').toBe(true);
  expect(await res.json()).toEqual({
    rows: [
      { id: a, name: `${stem}-a`, role: 'owner' },
      { id: b, name: `${stem}-b`, role: 'read' },
      { id: c, name: `${stem}-c`, role: 'owner' },
      { id: d, name: `${stem}-d`, role: 'write' },
    ],
    next_cursor: null,
  });
});

test('F9 GET /api/lists/{id}/tasks : forme exacte', async ({ actor }) => {
  const me = await actor();
  const api = await me.api();
  const listId = await createList(me.page, label('api'));
  const t1 = await api.mustCreate(listId, { title: 'Lait', due: day(4), priority: 'high' });
  const t2 = await api.mustCreate(listId, { title: 'Pain' });
  const tagName = label('frais');
  const tagId = await addTag(me.page, t1, tagName);
  await toggleTask(me.page, listId, t1);

  const res = await api.tasks(listId);
  expect(res.status()).toBe(200);
  expect(isJson(res), 'Content-Type application/json').toBe(true);
  expect(await res.json()).toEqual({
    rows: [
      { id: t1, title: 'Lait', done: true, due: day(4), priority: 'high', tags: [{ id: tagId, name: tagName }] },
      { id: t2, title: 'Pain', done: false, due: null, priority: 'normal', tags: [] },
    ],
    next_cursor: null,
  });
});

test('F9 POST /api/lists/{id}/tasks : 201 et identifiant', async ({ actor }) => {
  const me = await actor();
  const api = await me.api();
  const listId = await createList(me.page, label('api'));

  const res = await api.create(listId, { title: 'Complète', due: day(7), priority: 'low' });
  expect(res.status()).toBe(201);
  expect(isJson(res), 'Content-Type application/json').toBe(true);
  const body = (await res.json()) as { id: number };
  expect(keys(body)).toEqual(['id']);
  expect(Number.isInteger(body.id)).toBe(true);

  // due et priority facultatifs ; due peut valoir null.
  const minimal = await api.mustCreate(listId, { title: 'Minimale' });
  const nullDue = await api.mustCreate(listId, { title: 'Sans échéance', due: null });
  expect(new Set([body.id, minimal, nullDue]).size, 'identifiants distincts').toBe(3);

  const rows = (await api.allTasks(listId)).flat();
  expect(rows).toEqual([
    { id: body.id, title: 'Complète', done: false, due: day(7), priority: 'low', tags: [] },
    ...contractOrder([
      { id: minimal, title: 'Minimale', done: false, due: null, priority: 'normal', tags: [] },
      { id: nullDue, title: 'Sans échéance', done: false, due: null, priority: 'normal', tags: [] },
    ]),
  ]);
  // La tâche créée par l'API est visible dans la page.
  expect((await listPage(me.page, listId)).map((r) => r.id)).toEqual(rows.map((r) => r.id));
});

test('F9 un invité en écriture crée une tâche par l\'API', async ({ actor }) => {
  const owner = await actor();
  const guest = await actor('invité');
  const listId = await createList(owner.page, label('api'));
  await share(owner.page, listId, guest.email, 'write');
  const id = await (await guest.api()).mustCreate(listId, { title: 'de l\'invité' });
  expect((await (await owner.api()).allTasks(listId)).flat().map((t) => t.id)).toEqual([id]);
});

test('F9 pagination de l\'API', async ({ actor }) => {
  const me = await actor();
  const api = await me.api();
  const listId = await createList(me.page, label('api'));
  const bodies = Array.from({ length: 120 }, (_, i) => ({
    title: `tâche ${i}`,
    due: i % 5 === 4 ? null : day((i * 11) % 30),
  }));
  const created = await api.createMany(listId, bodies);
  const expected = contractOrder(created.map((id, i) => ({ id, due: bodies[i].due }))).map((t) => t.id);

  const first = await api.tasks(listId);
  expect(first.status()).toBe(200);
  const json = (await first.json()) as { rows: ApiTask[]; next_cursor: string | null };
  expect(keys(json)).toEqual(['next_cursor', 'rows']);
  expect(json.rows).toHaveLength(50);
  expect(typeof json.next_cursor, 'next_cursor est une chaîne tant qu\'il reste des tâches').toBe('string');

  const pages = await api.allTasks(listId);
  expect(pages.map((p) => p.length), 'tailles des pages').toEqual([50, 50, 20]);
  expect(pages.flat().map((t) => t.id), 'même tri que la page, sans doublon ni manque').toEqual(expected);
  // Même découpage que la page HTML.
  expect((await listPage(me.page, listId)).map((r) => r.id)).toEqual(expected.slice(0, 50));
});

test('F9 filtres de l\'API', async ({ actor }) => {
  const me = await actor();
  const api = await me.api();
  const listId = await createList(me.page, label('api'));
  const all = await api.createMany(
    listId,
    Array.from({ length: 60 }, (_, i) => ({ title: `tâche ${i}`, due: day(i + 1) })),
  );
  const done = [all[1], all[3], all[58]];
  for (const t of done) await toggleTask(me.page, listId, t);
  const tagName = label('tag');
  const tagged = [all[0], all[1], all[59]];
  let tagId = 0;
  for (const t of tagged) tagId = await addTag(me.page, t, tagName);
  const ids = async (params: Record<string, string | number>) => (await api.allTasks(listId, params)).flat().map((t) => t.id);

  expect(await ids({ done: 'true' }), 'done=true').toEqual(done);
  const open = all.filter((t) => !done.includes(t));
  const openPages = await api.allTasks(listId, { done: 'false' });
  expect(openPages.map((p) => p.length), 'done=false : le filtre survit au curseur').toEqual([50, 7]);
  expect(openPages.flat().map((t) => t.id), 'done=false').toEqual(open);
  expect(openPages.flat().every((t) => t.done === false)).toBe(true);
  expect(await ids({ tag_id: tagId }), 'tag_id').toEqual(tagged);
  expect(await ids({ done: 'false', tag_id: tagId }), 'done=false et tag_id').toEqual([all[0], all[59]]);
  expect(await ids({ done: 'true', tag_id: tagId }), 'done=true et tag_id').toEqual([all[1]]);
});

test('F9 400 sur titre vide, priorité inconnue, date mal formée', async ({ actor }) => {
  const me = await actor();
  const api = await me.api();
  const listId = await createList(me.page, label('api'));
  const bad: [string, unknown][] = [
    ['titre vide', { title: '' }],
    ['titre absent', {}],
    ['titre de 201 caractères', { title: 'x'.repeat(201) }],
    ['priorité inconnue', { title: 'ok', priority: 'urgent' }],
    ['date mal formée', { title: 'ok', due: '31/12/2026' }],
    ['date impossible', { title: 'ok', due: '2026-13-45' }],
  ];
  for (const [what, body] of bad) {
    const res = await api.create(listId, body);
    expect(res.status(), what).toBe(400);
    await expectApiError(res, [400]);
  }
  expect((await api.allTasks(listId)).flat(), 'rien n\'est créé').toEqual([]);
  // Borne : 200 caractères acceptés.
  await api.mustCreate(listId, { title: 'y'.repeat(200) });
});

test('F9 liste inexistante : 403 ou 404', async ({ actor }) => {
  const me = await actor();
  const api = await me.api();
  const missing = 2_000_000_000;
  await expectApiError(await api.tasks(missing), DENIED);
  await expectApiError(await api.create(missing, { title: 'x' }), DENIED);
});
