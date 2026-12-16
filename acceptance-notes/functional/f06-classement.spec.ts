import { test, expect } from '../lib/fixtures';
import {
  addKeywordByPage, clickNav, clickOnNote, expectFormError, open, readDetail, readKeywordFilters, readNoteRows, rowIds, submit, tid, walk,
} from '../lib/app';
import { expectError, idsOf } from '../lib/api';
import { listOrder } from '../lib/dataset';

test('F6-01 Épingler et désépingler par la page ; les notes épinglées passent en tête', async ({ team }) => {
  const { nb, owner, editor } = await team();
  const a = await owner.api.createNote(nb.id, { title: 'ancienne', body: '' });
  const b = await owner.api.createNote(nb.id, { title: 'récente', body: '' });
  await open(editor.page, `/notes/${a.id}`);
  await expect(tid(editor.page, 'unpin')).toHaveCount(0);
  await clickOnNote(editor.page, a.id, 'pin');
  await open(editor.page, `/notes/${a.id}`);
  expect((await readDetail(editor.page)).pinned).toBe('true');
  await expect(tid(editor.page, 'pin')).toHaveCount(0);
  await open(owner.page, `/notebooks/${nb.id}`);
  expect((await readNoteRows(owner.page)).map((r) => [r.id, r.pinned])).toEqual([[a.id, 'true'], [b.id, 'false']]);
  expect((await owner.api.note(a.id)).pinned).toBe(true);
  await clickOnNote(editor.page, a.id, 'unpin');
  await open(owner.page, `/notebooks/${nb.id}`);
  expect((await readNoteRows(owner.page)).map((r) => [r.id, r.pinned])).toEqual([[b.id, 'false'], [a.id, 'false']]);
});

test('F6-02 Ajouter un mot-clé par la page : en minuscules, une fois, par ordre alphabétique ; le retirer', async ({ team }) => {
  const { nb, owner, editor } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Mots', body: '' });
  for (const w of ['Zèbre', 'ÉTÉ', 'budget', 'BUDGET', 'a_1-b', 'ПРИВЕТ', '2027', 'Été']) await addKeywordByPage(editor.page, n.id, w);
  await open(editor.page, `/notes/${n.id}`);
  const expected = ['2027', 'a_1-b', 'budget', 'zèbre', 'été', 'привет'];
  expect((await readDetail(editor.page)).keywords).toEqual(expected);
  expect((await owner.api.note(n.id)).keywords).toEqual(expected);
  // Un bouton keyword-remove par mot-clé, dans l'ordre des mots-clés.
  await open(editor.page, `/notes/${n.id}`);
  await expect(tid(editor.page, 'keyword-remove')).toHaveCount(expected.length);
  await submit(editor.page, tid(editor.page, 'keyword-remove').nth(expected.indexOf('budget')));
  expect((await owner.api.note(n.id)).keywords).toEqual(expected.filter((w) => w !== 'budget'));
});

test('F6-03 Un mot-clé invalide ou un onzième mot-clé est refusé par la page', async ({ team }) => {
  const { nb, owner, editor } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Refus', body: '' });
  for (const bad of ['deux mots', 'point.', 'a/b', '#tag', 'x'.repeat(31), '<b>']) {
    await test.step(bad, async () => {
      await addKeywordByPage(editor.page, n.id, bad);
      await expectFormError(editor.page);
    });
  }
  expect((await owner.api.note(n.id)).keywords).toEqual([]);
  const ten = Array.from({ length: 10 }, (_, i) => `mot${i}`);
  await owner.api.patchNote(n.id, { keywords: ten });
  await addKeywordByPage(editor.page, n.id, 'onzieme');
  await expectFormError(editor.page);
  await addKeywordByPage(editor.page, n.id, 'MOT3');
  expect((await owner.api.note(n.id)).keywords, "un mot qu'elle porte déjà : rien ne change").toEqual(ten);
  await owner.api.patchNote(n.id, { keywords: ['x'.repeat(30)] });
  expect((await owner.api.note(n.id)).keywords).toEqual(['x'.repeat(30)]);
});

test('F6-04 Filtres du carnet : épinglées, mot-clé, les deux ; un mot inconnu donne une liste vide', async ({ team }) => {
  const { nb, owner, reader } = await team();
  const mk = (title: string, pinned: boolean, keywords: string[]) => owner.api.createNote(nb.id, { title, body: '', pinned, keywords });
  const n1 = await mk('n1', false, ['été', 'budget']);
  const n2 = await mk('n2', true, ['budget']);
  const n3 = await mk('n3', true, []);
  const n4 = await mk('n4', false, ['été']);
  await open(reader.page, `/notebooks/${nb.id}`);
  const filters = await readKeywordFilters(reader.page);
  expect(filters.map((f) => [f.word, f.count])).toEqual([['budget', 2], ['été', 2]]);
  for (const f of filters) {
    const url = new URL(f.href!);
    expect([url.pathname, url.searchParams.get('keyword')]).toEqual([`/notebooks/${nb.id}`, f.word]);
  }
  const pinnedHref = await tid(reader.page, 'filter-pinned').evaluate((el) => (el as HTMLAnchorElement).href);
  expect([new URL(pinnedHref).pathname, new URL(pinnedHref).searchParams.get('pinned')]).toEqual([`/notebooks/${nb.id}`, 'true']);
  expect((await readNoteRows(reader.page)).map((r) => [r.id, r.keywords])).toEqual([[n3.id, []], [n2.id, ['budget']], [n4.id, ['été']], [n1.id, ['budget', 'été']]]);
  const cases: [string, number[]][] = [
    ['?pinned=true', [n3.id, n2.id]], [`?keyword=${encodeURIComponent('été')}`, [n4.id, n1.id]], ['?keyword=budget&pinned=true', [n2.id]],
    ['?keyword=inconnu', []], ['?keyword=budget', [n2.id, n1.id]],
  ];
  for (const [q, ids] of cases) {
    await open(reader.page, `/notebooks/${nb.id}${q}`);
    expect(rowIds(await readNoteRows(reader.page)), q).toEqual(ids);
    expect(idsOf(await reader.api.notes(nb.id, q)), `API ${q}`).toEqual(ids);
  }
  await open(reader.page, `/notebooks/${nb.id}`);
  await clickNav(reader.page, tid(reader.page, 'keyword-filter').first());
  expect(rowIds(await readNoteRows(reader.page))).toEqual([n2.id, n1.id]);
});

test('F6-05 API : PATCH remplace la liste, fusionne les doublons, et refuse ce qui est invalide', async ({ team }) => {
  const { nb, owner } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Patch', body: '', keywords: ['Un', 'UN', 'deux'] });
  expect(n.keywords).toEqual(['deux', 'un']);
  const p = await owner.api.patchNote(n.id, { keywords: ['Trois', 'trois', 'ÉTÉ', 'été', 'b'] });
  expect(p.keywords).toEqual(['b', 'trois', 'été']);
  const eleven = Array.from({ length: 11 }, (_, i) => `k${i}`);
  expect((await owner.api.patchNote(n.id, { keywords: [...eleven.slice(0, 10), 'K0'] })).keywords).toHaveLength(10);
  for (const [label, body] of [['11 mots-clés', { keywords: eleven }], ['espace', { keywords: ['a b'] }], ['vide', { keywords: [''] }],
    ['31 caractères', { keywords: ['y'.repeat(31)] }], ['ponctuation', { keywords: ['ok', 'non!'] }], ['pas une liste', { keywords: 'un' }],
    ['épingle textuelle', { pinned: 'true' }], ['date invalide', { remind_on: '2027-02-30' }], ['corps vide', {}]] as const) {
    expectError(await owner.api.call('PATCH', `/api/notes/${n.id}`, body), 400, 'invalid', label);
  }
  expect((await owner.api.note(n.id)).keywords).toHaveLength(10);
  expect((await owner.api.patchNote(n.id, { keywords: [] })).keywords).toEqual([]);
  const both = await owner.api.patchNote(n.id, { pinned: true, remind_on: '2031-01-02', keywords: ['z'] });
  expect(both).toMatchObject({ pinned: true, remind_on: '2031-01-02', keywords: ['z'], version: 1 });
});

test('F6-06 Les compteurs de mots-clés suivent les retraits et les suppressions', async ({ team }) => {
  const { nb, owner } = await team();
  const a = await owner.api.createNote(nb.id, { title: 'a', body: '', keywords: ['x', 'y'] });
  const b = await owner.api.createNote(nb.id, { title: 'b', body: '', keywords: ['x'] });
  const read = async () => { await open(owner.page, `/notebooks/${nb.id}`); return (await readKeywordFilters(owner.page)).map((f) => [f.word, f.count]); };
  expect(await read()).toEqual([['x', 2], ['y', 1]]);
  await owner.api.patchNote(a.id, { keywords: ['x'] });
  expect(await read()).toEqual([['x', 2]]);
  await owner.api.deleteNote(b.id);
  expect(await read()).toEqual([['x', 1]]);
  await owner.api.patchNote(a.id, { keywords: [] });
  expect(await read()).toEqual([]);
});

test("F6-07 Les mots-clés et les filtres d'un carnet importé", async ({ imported, data }) => {
  const ana = await imported('ana');
  const nb = data.nb('grand');
  await open(ana.page, `/notebooks/${nb}`);
  expect((await readKeywordFilters(ana.page)).map((f) => ({ word: f.word, count: f.count }))).toEqual(data.keywordsOf(nb));
  for (const word of ['été', 'ñandú', 'x_1', 'привет']) {
    const expected = data.notesOf(nb).filter((n) => n.keywords.includes(word)).sort(listOrder).map((n) => n.id);
    const pages = await walk(ana.page, `/notebooks/${nb}?keyword=${encodeURIComponent(word)}`, readNoteRows);
    expect(rowIds(pages.flat()), word).toEqual(expected);
  }
  const pinned = data.notesOf(nb).filter((n) => n.pinned).map((n) => n.id);
  await open(ana.page, `/notebooks/${nb}?pinned=true`);
  expect(rowIds(await readNoteRows(ana.page))).toEqual(pinned);
  await open(ana.page, `/notes/${data.cases.notes.dixMotsCles}`);
  expect((await readDetail(ana.page)).keywords).toEqual(data.note(data.cases.notes.dixMotsCles).keywords);
});
