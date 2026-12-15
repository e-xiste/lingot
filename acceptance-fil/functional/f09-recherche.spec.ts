import { test, expect } from '../lib/fixtures';
import { expectFormError, expectNoFormError, newHandle, open, readAccounts, setField, submit, tid, visit } from '../lib/app';

const search = (q: string) => `/search?q=${encodeURIComponent(q)}`;

test('F9-01 La recherche rend les comptes dont l\'identifiant commence par le terme', async ({ imported, data }) => {
  const me = await imported('muet');
  for (const q of ['an', 'lia', 'li', 'membre_5', 'ved', 'quinze_lettres1']) {
    await open(me.page, '/search');
    await setField(tid(me.page, 'search-q'), q);
    await submit(me.page, tid(me.page, 'search-submit'));
    await expectNoFormError(me.page);
    expect(await readAccounts(me.page), q).toEqual(data.search(q));
  }
});

test('F9-02 Le résultat est trié par points de code', async ({ imported }) => {
  const me = await imported('muet');
  await open(me.page, search('tri'));
  expect(await readAccounts(me.page)).toEqual(['tri1', 'tri_', 'tri_2', 'tria']);
});

test('F9-03 Le résultat compte 20 comptes au plus', async ({ imported, data }) => {
  const me = await imported('muet');
  await open(me.page, search('mul'));
  const rows = await readAccounts(me.page);
  expect(rows).toHaveLength(20);
  expect(rows).toEqual(data.search('mul'));
});

test('F9-04 Le souligné et le pour-cent n\'ont aucun sens particulier', async ({ imported }) => {
  const me = await imported('muet');
  for (const [q, expected] of [['li_', ['li_a', 'li_b']], ['__', ['__init']], ['%%', []], ['l%', []], ['%a', []], ['ana%', []]] as const) {
    await open(me.page, search(q));
    await expectNoFormError(me.page);
    expect(await readAccounts(me.page), q).toEqual(expected);
  }
});

test('F9-05 Les majuscules du terme sont converties et ses espaces de bord retirés', async ({ imported }) => {
  const me = await imported('muet');
  for (const q of ['VED', 'Vedette', '  ved  ']) {
    await open(me.page, search(q));
    expect(await readAccounts(me.page), q).toEqual(['vedette']);
  }
});

test('F9-06 Un terme trop court ou trop long est refusé', async ({ imported }) => {
  const me = await imported('muet');
  for (const q of ['a', ' a ', 'a'.repeat(16)]) {
    await visit(me.page, search(q));
    await expectFormError(me.page);
    expect(await readAccounts(me.page), q).toEqual([]);
  }
  await open(me.page, search('a'.repeat(15)));
  await expectNoFormError(me.page);
});

test('F9-07 Sans terme, la page ne montre aucun résultat', async ({ imported }) => {
  const me = await imported('muet');
  await open(me.page, '/search');
  await expectNoFormError(me.page);
  expect(await readAccounts(me.page)).toEqual([]);
});

test('F9-08 Un compte neuf se trouve aussitôt', async ({ account }) => {
  const a = await account({ handle: newHandle() });
  await open(a.page, search(a.handle.slice(0, 12)));
  expect(await readAccounts(a.page)).toContain(a.handle);
});
