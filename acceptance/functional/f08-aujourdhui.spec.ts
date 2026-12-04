import { test, expect } from '../lib/fixtures';
import { contractOrder, createList, label, open, scrapeTasks, share, toggleTask } from '../lib/app';
import { day } from '../lib/env';

test('F8 tâches dues aujourd\'hui et passées, de listes propres et partagées, triées par échéance puis identifiant', async ({ actor }) => {
  const me = await actor();
  const friend = await actor('ami');
  const stranger = await actor('tiers');
  const mine = await me.api();
  const theirs = await friend.api();
  const nameA = label('à moi A');
  const nameB = label('à moi B');
  const nameS = label('partagée');
  const a = await createList(me.page, nameA);
  const b = await createList(me.page, nameB);
  const s = await createList(friend.page, nameS);
  await share(friend.page, s, me.email, 'read');
  const hidden = await createList(stranger.page, label('étrangère'));
  await (await stranger.api()).mustCreate(hidden, { title: 'invisible', due: day(-1) });

  // Attendues : échéances mêlées entre les trois listes, avec des égalités.
  const expected: { id: number; due: string; title: string; listName: string }[] = [];
  const plan: [typeof mine, number, string, number][] = [
    [mine, a, nameA, 0], [theirs, s, nameS, -3], [mine, b, nameB, -1], [mine, a, nameA, -3],
    [theirs, s, nameS, 0], [mine, b, nameB, -30], [mine, a, nameA, -1],
  ];
  for (const [api, listId, listName, offset] of plan) {
    const title = label('attendue');
    expected.push({ id: await api.mustCreate(listId, { title, due: day(offset) }), due: day(offset), title, listName });
  }
  // Exclues : future, sans échéance, terminées (due aujourd'hui et passée), dans une liste propre et une partagée.
  await mine.mustCreate(a, { title: 'future', due: day(1) });
  await mine.mustCreate(a, { title: 'sans échéance' });
  await theirs.mustCreate(s, { title: 'future partagée', due: day(2) });
  await toggleTask(me.page, a, await mine.mustCreate(a, { title: 'terminée aujourd\'hui', due: day(0) }));
  await toggleTask(me.page, b, await mine.mustCreate(b, { title: 'terminée passée', due: day(-5) }));
  await toggleTask(friend.page, s, await theirs.mustCreate(s, { title: 'terminée partagée', due: day(-2) }));

  await open(me.page, '/today');
  const rows = await scrapeTasks(me.page);
  const want = contractOrder(expected);
  expect(rows.map((r) => r.id)).toEqual(want.map((t) => t.id));
  expect(rows.map((r) => ({ title: r.title, due: r.due, listName: r.listName }))).toEqual(
    want.map((t) => ({ title: t.title, due: t.due, listName: t.listName })),
  );
});

test('F8 page vide sans tâche due', async ({ actor }) => {
  const me = await actor();
  const listId = await createList(me.page, label('liste'));
  await (await me.api()).mustCreate(listId, { title: 'future', due: day(3) });
  await open(me.page, '/today');
  expect(await scrapeTasks(me.page)).toEqual([]);
});

test('F8 200 tâches au plus', async ({ actor }) => {
  const me = await actor();
  const api = await me.api();
  const listId = await createList(me.page, label('retards'));
  await api.createMany(
    listId,
    Array.from({ length: 205 }, (_, i) => ({ title: `en retard ${i}`, due: day(-1 - (i % 9)) })),
  );
  await open(me.page, '/today');
  expect(await scrapeTasks(me.page)).toHaveLength(200);
});
