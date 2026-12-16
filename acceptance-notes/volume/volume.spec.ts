import fs from 'node:fs';
import path from 'node:path';
import readline from 'node:readline';
import { test, expect, type Visitor } from '../lib/fixtures';
import { clickNav, createToken, login, open, readKeywordFilters, readMembers, readNoteRows, readNotebooks, readReminders, rowIds, tid, walk } from '../lib/app';
import { Api, idsOf, type ApiNote } from '../lib/api';
import { DATA_DIR, today } from '../lib/env';

/**
 * Groupe « volume » : exige le grand jeu importé. Exactitude seulement : la mesure des latences est faite
 * ailleurs. Les attentes viennent de <jeu>.cas.json, recalculé de façon indépendante par tools/check-data.
 * Les tests ne font que lire (sessions et jetons mis à part) : on peut les relancer sans réimporter.
 */
type Cases = {
  taille: string;
  reduction: number;
  partage: { id: number; name: string; owner: number; members: number; note_count: number; top: number[]; keywords: Record<string, number>; rareKeyword: string; ephemere: number[] };
  echantillon: { id: number; note_count: number; order: number[] };
  compte: {
    id: number; email: string;
    notebooks: { id: number; name: string; role: string; note_count: number }[];
    search: { one: string; two: string; oneIds: number[]; twoIds: number[] };
    reminders: { count: number; first: number[] };
  };
};

let cases: Cases;
const passwords = new Map<number, string>();

test.beforeAll(async () => {
  cases = JSON.parse(fs.readFileSync(`${DATA_DIR}.cas.json`, 'utf8')) as Cases;
  if (cases.taille !== 'grand') throw new Error(`le groupe volume exige le grand jeu ; ${DATA_DIR} est le ${cases.taille} jeu`);
  // Ni l'adresse ni le mot de passe du grand jeu ne contiennent de virgule ou de guillemet.
  const lines = readline.createInterface({ input: fs.createReadStream(path.join(DATA_DIR, 'users.csv')) });
  for await (const line of lines) {
    const [id, , password] = line.split(',', 3);
    if (id === String(cases.compte.id) || id === String(cases.partage.owner)) passwords.set(Number(id), password);
  }
});

async function connect(visitor: () => Promise<Visitor>, id: number): Promise<Visitor & { api: Api }> {
  const v = await visitor();
  await login(v.page, { email: `compte${id}@example.test`, password: passwords.get(id)! });
  return { ...v, api: new Api(await createToken(v.page)) };
}

test('V1-01 Le carnet partagé : 200 000 notes au compteur, 5 000 membres', async ({ visitor }) => {
  test.setTimeout(300_000);
  const o = await connect(visitor, cases.partage.owner);
  const s = cases.partage;
  expect(await o.api.notebook(s.id)).toMatchObject({ id: s.id, name: s.name, role: 'owner', note_count: s.note_count });
  await open(o.page, '/');
  expect((await readNotebooks(o.page)).find((r) => r.id === s.id)).toMatchObject({ role: 'owner', count: s.note_count });
  const members = await o.api.members(s.id);
  expect(members).toHaveLength(s.members);
  expect(members[0]).toMatchObject({ user_id: s.owner, role: 'owner' });
  expect(new Set(members.map((m) => m.user_id)).size).toBe(s.members);
  await open(o.page, `/notebooks/${s.id}/members`);
  const rows = await readMembers(o.page);
  expect(rows.map((r) => r.userId)).toEqual(members.map((m) => m.user_id));
});

test('V1-02 Le carnet partagé : la tête de liste, page par page, et le filtre des épinglées', async ({ visitor }) => {
  test.setTimeout(300_000);
  const c = await connect(visitor, cases.compte.id);
  const s = cases.partage;
  await open(c.page, `/notebooks/${s.id}`);
  expect(rowIds(await readNoteRows(c.page))).toEqual(s.top.slice(0, 20));
  await clickNav(c.page, tid(c.page, 'next-page').first());
  expect(rowIds(await readNoteRows(c.page))).toEqual(s.top.slice(20, 40));
  const first = await c.api.list<ApiNote>(`/api/notebooks/${s.id}/notes`, { limit: 40 });
  expect(idsOf(first.rows)).toEqual(s.top);
  expect(typeof first.next_cursor).toBe('string');
  const pinned = await c.api.list<ApiNote>(`/api/notebooks/${s.id}/notes`, { pinned: 'true', limit: 40 });
  expect(idsOf(pinned.rows)).toEqual(s.top.filter((id) => first.rows.find((n) => n.id === id)!.pinned));
});

test('V1-03 Le carnet partagé : compteurs des mots-clés, et toutes les notes du mot-clé rare', async ({ visitor }) => {
  test.setTimeout(300_000);
  const c = await connect(visitor, cases.compte.id);
  const s = cases.partage;
  await open(c.page, `/notebooks/${s.id}`);
  expect(Object.fromEntries((await readKeywordFilters(c.page)).map((f) => [f.word, f.count]))).toEqual(s.keywords);
  expect((await readKeywordFilters(c.page)).map((f) => f.word)).toEqual(Object.keys(s.keywords));
  expect(idsOf(await c.api.rows<ApiNote>(`/api/notebooks/${s.id}/notes?keyword=${encodeURIComponent(s.rareKeyword)}`, 100))).toEqual(s.ephemere);
  const pages = await walk(c.page, `/notebooks/${s.id}?keyword=${encodeURIComponent(s.rareKeyword)}`, readNoteRows);
  expect(rowIds(pages.flat())).toEqual(s.ephemere);
  for (const r of pages.flat()) expect(r.keywords).toContain(s.rareKeyword);
});

test("V1-04 Le compte échantillon : ses carnets, ses rôles et leurs compteurs", async ({ visitor }) => {
  test.setTimeout(300_000);
  const c = await connect(visitor, cases.compte.id);
  const expected = cases.compte.notebooks;
  await open(c.page, '/');
  expect((await readNotebooks(c.page)).map((r) => ({ id: r.id, name: r.name, role: r.role, note_count: r.count }))).toEqual(expected);
  expect((await c.api.notebooks()).map(({ id, name, role, note_count }) => ({ id, name, role, note_count }))).toEqual(expected);
});

test('V1-05 La recherche du compte échantillon : un mot rare, puis deux mots, en entier', async ({ visitor }) => {
  test.setTimeout(300_000);
  const c = await connect(visitor, cases.compte.id);
  const s = cases.compte.search;
  expect(idsOf(await c.api.search(s.one))).toEqual(s.oneIds);
  expect(idsOf(await c.api.search(s.two))).toEqual(s.twoIds);
  expect(idsOf(await c.api.search(s.one.toUpperCase()))).toEqual(s.oneIds);
  const pages = await walk(c.page, `/search?q=${encodeURIComponent(s.one)}`, readNoteRows);
  expect(rowIds(pages.flat())).toEqual(s.oneIds);
});

test('V1-06 Les rappels du compte échantillon : nombre exact, tête de liste, retards', async ({ visitor }) => {
  test.setTimeout(600_000);
  const c = await connect(visitor, cases.compte.id);
  const r = cases.compte.reminders;
  const all = await c.api.rows<ApiNote>('/api/reminders', 100);
  expect(all).toHaveLength(r.count);
  expect(idsOf(all.slice(0, 100))).toEqual(r.first);
  for (let i = 1; i < all.length; i++) expect(all[i - 1].remind_on! <= all[i].remind_on!, `ordre des rappels en ${i}`).toBe(true);
  await open(c.page, '/reminders');
  const page = await readReminders(c.page);
  expect(page.map((x) => x.noteId)).toEqual(r.first.slice(0, 50));
  const t = today();
  for (const x of page) expect(x.overdue, `note ${x.noteId}`).toBe(String(x.remindOn! < t));
  await clickNav(c.page, tid(c.page, 'next-page').first());
  expect((await readReminders(c.page)).map((x) => x.noteId)).toEqual(r.first.slice(50, 100));
});

test("V1-07 Le carnet échantillon se parcourt en entier, par les pages et par l'API", async ({ visitor }) => {
  test.setTimeout(300_000);
  const c = await connect(visitor, cases.compte.id);
  const e = cases.echantillon;
  expect((await c.api.notebook(e.id)).note_count).toBe(e.note_count);
  const pages = await walk(c.page, `/notebooks/${e.id}`, readNoteRows);
  expect(rowIds(pages.flat())).toEqual(e.order);
  for (const limit of [7, 100]) expect(idsOf((await c.api.all<ApiNote>(`/api/notebooks/${e.id}/notes`, limit)).flat()), `limit ${limit}`).toEqual(e.order);
});
