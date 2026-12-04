import { test, expect } from '../lib/fixtures';
import {
  addTag, allListPages, clickNav, contractOrder, createList, label, listPage, open, scrapeTasks, tid, toggleTask,
} from '../lib/app';
import { day } from '../lib/env';

const ids = (rows: { id: number }[]) => rows.map((r) => r.id);
const sorted = (xs: number[]) => [...xs].sort((a, b) => a - b);

test('F5 tri par échéance, sans échéance en dernier, égalités départagées par identifiant', async ({ actor }) => {
  const user = await actor();
  const api = await user.api();
  const listId = await createList(user.page, label('tri'));
  const dues = [day(3), day(1), null, day(1), day(-2), null, day(3), day(0), day(1)];
  const tasks: { id: number; due: string | null }[] = [];
  for (const [i, due] of dues.entries()) {
    tasks.push({ id: await api.mustCreate(listId, { title: `tâche ${i}`, due }), due });
  }
  const expected = contractOrder(tasks);
  const rows = await listPage(user.page, listId);
  expect(ids(rows)).toEqual(ids(expected));
  expect(rows.map((r) => r.due)).toEqual(expected.map((t) => t.due ?? ''));
});

test('F5 filtres ouvertes, terminées, par étiquette, et combinés', async ({ actor }) => {
  const user = await actor();
  const { page } = user;
  const api = await user.api();
  const listId = await createList(page, label('filtres'));
  const [t1, t2, t3, t4, t5, t6] = await api.createMany(
    listId,
    [1, 2, 3, 4, 5, 6].map((i) => ({ title: `tâche ${i}`, due: day(i) })),
  );
  const nameA = label('a');
  const nameB = label('b');
  const a = await addTag(page, t1, nameA);
  expect(await addTag(page, t2, nameA)).toBe(a);
  const b = await addTag(page, t2, nameB);
  expect(await addTag(page, t3, nameB)).toBe(b);
  await addTag(page, t4, nameA);
  for (const t of [t2, t4, t5]) await toggleTask(page, listId, t);

  const all = await listPage(page, listId);
  expect(ids(all), 'sans filtre').toEqual([t1, t2, t3, t4, t5, t6]);
  expect(all.map((r) => r.done)).toEqual(['false', 'true', 'false', 'true', 'true', 'false']);

  const done = await listPage(page, listId, '?done=true');
  expect(ids(done), 'done=true').toEqual([t2, t4, t5]);
  expect(done.every((r) => r.done === 'true')).toBe(true);

  const opened = await listPage(page, listId, '?done=false');
  expect(ids(opened), 'done=false').toEqual([t1, t3, t6]);
  expect(opened.every((r) => r.done === 'false')).toBe(true);

  expect(ids(await listPage(page, listId, `?tag_id=${a}`)), 'tag_id=a').toEqual([t1, t2, t4]);
  expect(ids(await listPage(page, listId, `?tag_id=${b}`)), 'tag_id=b').toEqual([t2, t3]);
  expect(ids(await listPage(page, listId, `?done=false&tag_id=${a}`)), 'done=false et tag_id=a').toEqual([t1]);
  expect(ids(await listPage(page, listId, `?done=true&tag_id=${a}`)), 'done=true et tag_id=a').toEqual([t2, t4]);
  expect(ids(await listPage(page, listId, `?done=true&tag_id=${b}`)), 'done=true et tag_id=b').toEqual([t2]);

  // Le lien tag-filter de l'étiquette mène à la liste filtrée.
  await open(page, `/lists/${listId}`);
  await clickNav(page, page.locator(`[data-testid="tag-filter"][data-tag-id="${a}"]`));
  expect(ids(await scrapeTasks(page)), 'clic sur tag-filter').toEqual([t1, t2, t4]);
});

test('F5 120 tâches donnent 50, 50, 20 sur trois pages sans doublon ni manque', async ({ actor }) => {
  const user = await actor();
  const api = await user.api();
  const listId = await createList(user.page, label('pages'));
  // 100 échéances sur 25 jours (égalités nombreuses), 20 tâches sans échéance, ordre de création mêlé.
  const bodies = Array.from({ length: 120 }, (_, i) => ({
    title: `tâche ${i}`,
    due: i % 6 === 5 ? null : day(((i * 7) % 25) - 5),
  }));
  const created = await api.createMany(listId, bodies);
  const expected = ids(contractOrder(created.map((id, i) => ({ id, due: bodies[i].due }))));

  const { pages } = await allListPages(user.page, listId);
  expect(pages.map((p) => p.length), 'tailles des pages').toEqual([50, 50, 20]);
  const seen = pages.flat().map((r) => r.id);
  expect(new Set(seen).size, 'aucun doublon').toBe(120);
  expect(sorted(seen), 'aucun manque').toEqual(sorted(created));
  expect(seen, 'ordre du contrat sur les trois pages').toEqual(expected);
});

test('F5 next-page absent à la dernière page', async ({ actor }) => {
  const user = await actor();
  const { page } = user;
  const api = await user.api();
  const listId = await createList(page, label('bornes'));
  await api.createMany(listId, Array.from({ length: 50 }, (_, i) => ({ title: `tâche ${i}` })));
  expect(await listPage(page, listId), '50 tâches : une seule page').toHaveLength(50);
  await expect(tid(page, 'next-page'), 'pas de next-page pour exactement 50 tâches').toHaveCount(0);

  await api.mustCreate(listId, { title: 'la 51e' });
  expect(await listPage(page, listId)).toHaveLength(50);
  await expect(tid(page, 'next-page'), 'next-page dès 51 tâches').toHaveCount(1);
  await clickNav(page, tid(page, 'next-page'));
  expect(await scrapeTasks(page)).toHaveLength(1);
  await expect(tid(page, 'next-page'), 'pas de next-page à la dernière page').toHaveCount(0);
});

test('F5 les filtres survivent à la pagination', async ({ actor }) => {
  test.setTimeout(180_000);
  const user = await actor();
  const { page } = user;
  const api = await user.api();
  const listId = await createList(page, label('filtres-pages'));
  // 70 tâches aux échéances croissantes : leur rang est leur ordre de création.
  const all = await api.createMany(
    listId,
    Array.from({ length: 70 }, (_, i) => ({ title: `tâche ${i}`, due: day(i + 1) })),
  );
  // Terminées : rangs 52 à 55, donc en deuxième page sans filtre.
  const done = all.slice(51, 55);
  for (const t of done) await toggleTask(page, listId, t);
  const open_ = all.filter((t) => !done.includes(t));
  // Étiquetées : les 3 premières et les 53 dernières (56 tâches, dont les 4 terminées).
  const tagName_ = label('page');
  const tagged = [...all.slice(0, 3), ...all.slice(17)];
  let tagId = 0;
  for (const t of tagged) tagId = await addTag(page, t, tagName_);

  const param = (href: string, key: string) => new URL(href).searchParams.get(key);

  let res = await allListPages(page, listId, '?done=false');
  expect(res.pages.map((p) => p.length), 'done=false : tailles').toEqual([50, 16]);
  expect(ids(res.pages.flat()), 'done=false : tâches').toEqual(open_);
  expect(param(res.nextHrefs[0], 'done'), 'next-page garde done=false').toBe('false');
  expect(param(res.nextHrefs[0], 'cursor'), 'next-page porte un curseur').toBeTruthy();

  res = await allListPages(page, listId, `?tag_id=${tagId}`);
  expect(res.pages.map((p) => p.length), 'tag_id : tailles').toEqual([50, 6]);
  expect(ids(res.pages.flat()), 'tag_id : tâches').toEqual(tagged);
  expect(param(res.nextHrefs[0], 'tag_id'), 'next-page garde tag_id').toBe(String(tagId));

  res = await allListPages(page, listId, `?done=false&tag_id=${tagId}`);
  const both = tagged.filter((t) => !done.includes(t));
  expect(res.pages.map((p) => p.length), 'done=false et tag_id : tailles').toEqual([50, 2]);
  expect(ids(res.pages.flat()), 'done=false et tag_id : tâches').toEqual(both);
  expect(param(res.nextHrefs[0], 'done')).toBe('false');
  expect(param(res.nextHrefs[0], 'tag_id')).toBe(String(tagId));

  res = await allListPages(page, listId, '?done=true');
  expect(ids(res.pages.flat()), 'done=true').toEqual(done);
  expect(res.nextHrefs, 'done=true : une seule page').toEqual([]);
});
