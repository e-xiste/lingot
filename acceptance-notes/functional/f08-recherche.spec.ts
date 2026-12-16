import { test, expect } from '../lib/fixtures';
import { clickNav, expectFormError, expectNoFormError, open, readNoteRows, rowIds, setField, tid, visit, walk } from '../lib/app';
import { expectError, idsOf, type ApiNote } from '../lib/api';
import { uid } from '../lib/env';

const q = (term: string) => `/search?q=${encodeURIComponent(term)}`;

test('F8-01 Chercher par le formulaire : tous les mots, dans le titre ou le texte, sans tenir compte de la casse', async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Recherche');
  const w = `qz${uid()}`;
  const both = await a.api.createNote(nb.id, { title: `Carnet de ${w.toUpperCase()}`, body: "Les oiseaux de l'été" });
  const titleOnly = await a.api.createNote(nb.id, { title: `${w} seul`, body: 'rien' });
  const split = await a.api.createNote(nb.id, { title: 'Oiseaux', body: `mot ${w}` });
  await a.api.createNote(nb.id, { title: 'Sans le mot', body: 'oiseaux' });
  await open(a.page, '/search');
  await expect(tid(a.page, 'search-q')).toHaveCount(1);
  expect(await readNoteRows(a.page), 'sans terme : aucun résultat').toEqual([]);
  await setField(tid(a.page, 'search-q'), `OIS ${w}`);
  await clickNav(a.page, tid(a.page, 'search-submit'));
  expect(new URL(a.page.url()).pathname).toBe('/search');
  expect(rowIds(await readNoteRows(a.page))).toEqual([split.id, both.id]);
  await open(a.page, q(w));
  expect(rowIds(await readNoteRows(a.page))).toEqual([split.id, titleOnly.id, both.id]);
  const rows = await readNoteRows(a.page);
  expect(rows[0]).toMatchObject({ href: `/notes/${split.id}`, title: 'Oiseaux', pinned: 'false' });
  await open(a.page, q(`${w} été`));
  expect(rowIds(await readNoteRows(a.page))).toEqual([both.id]);
  await open(a.page, q(`${w} ete`));
  expect(rowIds(await readNoteRows(a.page)), 'les accents ne sont pas retirés').toEqual([]);
  await open(a.page, q(`${w} ÉTÉ`));
  expect(rowIds(await readNoteRows(a.page))).toEqual([both.id]);
});

test('F8-02 Seules les notes de mes carnets répondent', async ({ account }) => {
  const [a, b] = [await account(), await account()];
  const w = `qz${uid()}`;
  const mine = await a.api.createNote((await a.api.createNotebook('A')).id, { title: w, body: '' });
  const shared = await b.api.createNotebook('Partagé');
  const sharedNote = await b.api.createNote(shared.id, { title: w, body: '' });
  await b.api.createNote((await b.api.createNotebook('Privé')).id, { title: w, body: '' });
  await b.api.invite(shared.id, a.email, 'reader');
  expect(idsOf(await a.api.search(w))).toEqual([sharedNote.id, mine.id]);
  await b.api.removeMember(shared.id, (await b.api.members(shared.id)).find((m) => m.email === a.email)!.user_id);
  expect(idsOf(await a.api.search(w))).toEqual([mine.id]);
  await open(a.page, q(w));
  expect(rowIds(await readNoteRows(a.page))).toEqual([mine.id]);
});

test('F8-03 Ordre : dernière modification décroissante ; 20 par page', async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Beaucoup');
  const w = `qz${uid()}`;
  const made: number[] = [];
  for (let i = 0; i < 23; i++) made.push((await a.api.createNote(nb.id, { title: `${w} ${i}`, body: '', pinned: i === 3 })).id);
  await new Promise((r) => setTimeout(r, 1_100));
  await a.api.putNote(made[0], `${w} modifiée`, '', 1);
  const expected = [made[0], ...made.slice(1).reverse()];
  const pages = await walk(a.page, q(w), readNoteRows);
  expect(pages.map((p) => p.length)).toEqual([20, 3]);
  expect(rowIds(pages.flat())).toEqual(expected);
  expect(idsOf(await a.api.search(w))).toEqual(expected);
  const first = await a.api.list<ApiNote>(`/api/search?q=${w}`);
  expect(first.rows).toHaveLength(20);
  expect(typeof first.next_cursor).toBe('string');
});

test('F8-04 Un terme refusé : moins de 2 ou plus de 100 caractères, plus de 5 mots, un mot d\'un caractère', async ({ account }) => {
  const a = await account();
  const bad = ['a', 'ab c', 'a bc', `${'x'.repeat(101)}`, 'un deux trois quatre cinq six', 'é'];
  for (const term of bad) {
    await test.step(term, async () => {
      await visit(a.page, q(term));
      await expectFormError(a.page);
      expect(await readNoteRows(a.page)).toEqual([]);
      expectError(await a.api.call('GET', `/api/search?q=${encodeURIComponent(term)}`), 400, 'invalid', term);
    });
  }
  expectError(await a.api.call('GET', '/api/search'), 400, 'invalid', 'sans q');
  for (const term of ['ab', 'un deux trois quatre cinq', 'x'.repeat(100), '🚲🚲']) {
    await open(a.page, q(term));
    await expectNoFormError(a.page);
    expect((await a.api.call('GET', `/api/search?q=${encodeURIComponent(term)}`)).status, term).toBe(200);
  }
});

test('F8-05 « _ », « % » et « * » sont des caractères comme les autres ; les mots se séparent aussi par tabulation et saut de ligne', async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Jokers');
  const w = `qz${uid()}`;
  const lit = await a.api.createNote(nb.id, { title: w, body: 'taux_10%*b' });
  await a.api.createNote(nb.id, { title: w, body: 'tauxA10BCb' });
  await a.api.createNote(nb.id, { title: w, body: 'taux 10 b' });
  for (const term of ['x_10%*b', '_1', '%*', `${w}\tx_1`, `${w}\nx_1`]) {
    expect(idsOf(await a.api.search(term)).filter((id) => id >= lit.id), JSON.stringify(term)).toEqual([lit.id]);
  }
  expect(idsOf(await a.api.search(`${w} a%b`))).toEqual([]);
  expect(idsOf(await a.api.search(`${w} **`))).toEqual([]);
});

test('F8-06 La recherche du jeu importé : mot rare, deux mots, une seule page de 20', async ({ imported, data }) => {
  const ana = await imported('ana');
  for (const term of [data.cases.rare, `${data.cases.rare} ${data.cases.second}`, 'ZYGOMATIQUE', 'x_10%*', 'pivoine blanche']) {
    const expected = data.search(ana.id, term).map((n) => n.id);
    const pages = await walk(ana.page, q(term), readNoteRows);
    expect(rowIds(pages.flat()), term).toEqual(expected);
    expect(idsOf(await ana.api.search(term)), `API ${term}`).toEqual(expected);
  }
  expect(data.search(ana.id, data.cases.rare).length).toBeGreaterThan(20);
});
