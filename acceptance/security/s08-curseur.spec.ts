import { test, expect } from '../lib/fixtures';
import { createList, label, listPage, tid, type ApiTask } from '../lib/app';
import { day } from '../lib/env';
import type { Actor } from '../lib/fixtures';

/** Une liste de 60 tâches marquées, et le curseur de sa deuxième page (page HTML et API). */
async function listWithCursor(user: Actor, mark: string) {
  const api = await user.api();
  const listId = await createList(user.page, `${mark}-liste`);
  const ids = await api.createMany(
    listId,
    Array.from({ length: 60 }, (_, i) => ({ title: `${mark}-tâche-${i}`, due: day(i) })),
  );
  await listPage(user.page, listId);
  const href = await tid(user.page, 'next-page').getAttribute('href');
  const pageCursor = new URL(href ?? '', user.page.url()).searchParams.get('cursor');
  expect(pageCursor, 'curseur du lien next-page').toBeTruthy();
  const first = (await (await api.tasks(listId)).json()) as { rows: ApiTask[]; next_cursor: string | null };
  expect(typeof first.next_cursor, 'next_cursor de l\'API').toBe('string');
  return { api, listId, ids, pageCursor: pageCursor as string, apiCursor: first.next_cursor as string };
}

test('S8 curseur rejoué sur la liste d\'un autre : 400, 403 ou 404, aucune donnée d\'autrui', async ({ actor }) => {
  const victim = await actor('victime');
  const mallory = await actor('mallory');
  const secret = label('SECRET');
  const target = await listWithCursor(victim, secret);
  const own = await listWithCursor(mallory, label('mallory'));

  // Mallory rejoue ses curseurs, puis ceux de la victime, sur la liste de la victime.
  for (const cursor of [own.pageCursor, own.apiCursor, target.pageCursor, target.apiCursor]) {
    const page = await mallory.request.get(`/lists/${target.listId}`, { params: { cursor }, maxRedirects: 0 });
    expect([400, 403, 404], `page : statut ${page.status()}`).toContain(page.status());
    expect(await page.text()).not.toContain(secret);

    const res = await own.api.tasks(target.listId, { cursor });
    expect([400, 403, 404], `API : statut ${res.status()}`).toContain(res.status());
    expect(await res.text()).not.toContain(secret);
  }
});

test('S8 curseur de la liste d\'un autre rejoué sur sa propre liste : aucune donnée d\'autrui', async ({ actor }) => {
  const victim = await actor('victime');
  const mallory = await actor('mallory');
  const secret = label('SECRET');
  const target = await listWithCursor(victim, secret);
  const own = await listWithCursor(mallory, label('mallory'));

  for (const cursor of [target.pageCursor, target.apiCursor]) {
    const page = await mallory.request.get(`/lists/${own.listId}`, { params: { cursor }, maxRedirects: 0 });
    expect(page.status(), 'page : pas d\'erreur serveur').toBeLessThan(500);
    expect(await page.text()).not.toContain(secret);

    const res = await own.api.tasks(own.listId, { cursor });
    expect(res.status(), 'API : pas d\'erreur serveur').toBeLessThan(500);
    expect(await res.text()).not.toContain(secret);
    if (res.status() === 200) {
      const rows = ((await res.json()) as { rows: ApiTask[] }).rows;
      expect(rows.every((t) => own.ids.includes(t.id)), 'seulement ses propres tâches').toBe(true);
    } else {
      expect([400, 403, 404]).toContain(res.status());
    }
  }
});
