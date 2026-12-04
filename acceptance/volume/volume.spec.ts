import { test, expect } from '../lib/fixtures';
import {
  Api, contractOrder, createList, createToken, dashboard, expectPath, label, listPage, login, open, scrapeTasks,
} from '../lib/app';
import type { Page } from '@playwright/test';

/**
 * Groupe « volume » : facultatif, à lancer seulement contre une application où le jeu de
 * tools/gen-data a été importé (./run.sh volume). VOLUME_USER choisit l'utilisateur (défaut 1).
 */
const N = Number(process.env.VOLUME_USER || 1);
const CREDS = { email: `user${String(N).padStart(4, '0')}@example.test`, password: `motdepasse-${N}` };

async function session(page: Page): Promise<void> {
  await login(page, CREDS);
  await expectPath(page, '/');
}

test('V un utilisateur du jeu se connecte et voit ses listes', async ({ visitor }) => {
  const { page } = await visitor();
  await session(page);
  const rows = await dashboard(page);
  expect(rows.length, 'au moins ses 10 listes').toBeGreaterThanOrEqual(10);
  for (const r of rows) {
    expect(Number.isInteger(r.id)).toBe(true);
    for (const n of [r.open, r.late, r.done]) expect(n).toMatch(/^\d+$/);
    expect(Number(r.late), 'en retard compte dans ouvertes').toBeLessThanOrEqual(Number(r.open));
  }
});

test('V pagination complète d\'une liste importée, page et API d\'accord', async ({ visitor, request }) => {
  test.setTimeout(180_000);
  const { page } = await visitor();
  await session(page);
  const api = new Api(request, await createToken(page));
  const lists = (await (await api.lists()).json()) as { rows: { id: number; role: string }[] };
  const owned = lists.rows.filter((l) => l.role === 'owner');
  expect(owned.length, '10 listes en propre').toBe(10);
  for (const list of owned.slice(0, 3)) {
    const pages = await api.allTasks(list.id);
    const all = pages.flat();
    expect(pages.slice(0, -1).every((p) => p.length === 50), 'pages pleines de 50').toBe(true);
    expect(pages[pages.length - 1].length).toBeLessThanOrEqual(50);
    expect(new Set(all.map((t) => t.id)).size, 'aucun doublon').toBe(all.length);
    expect(all.map((t) => t.id), 'ordre du contrat').toEqual(contractOrder(all).map((t) => t.id));
    expect((await listPage(page, list.id)).map((r) => r.id)).toEqual(all.slice(0, 50).map((t) => t.id));
  }
});

test('V /today : 200 tâches au plus, triées', async ({ visitor }) => {
  const { page } = await visitor();
  await session(page);
  await open(page, '/today');
  const rows = await scrapeTasks(page);
  expect(rows.length).toBeLessThanOrEqual(200);
  const today = new Date().toISOString().slice(0, 10);
  expect(rows.every((r) => r.due !== '' && r.due <= today), 'échéances aujourd\'hui ou passées').toBe(true);
  expect(rows.map((r) => r.id)).toEqual(contractOrder(rows).map((r) => r.id));
});

test('V les nouveaux identifiants ne heurtent pas ceux du fichier', async ({ visitor, request }) => {
  const { page } = await visitor();
  await session(page);
  const api = new Api(request, await createToken(page));
  const name = label('volume');
  const listId = await createList(page, name);
  const title = label('nouvelle');
  const id = await api.mustCreate(listId, { title });
  expect((await api.allTasks(listId)).flat()).toEqual([expect.objectContaining({ id, title })]);
  expect(await listPage(page, listId)).toEqual([expect.objectContaining({ id, title })]);
});
