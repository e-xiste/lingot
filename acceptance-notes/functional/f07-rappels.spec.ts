import { test, expect } from '../lib/fixtures';
import { expectFormError, open, readDetail, readReminders, remindByPage, walk } from '../lib/app';
import { idsOf, type ApiNote } from '../lib/api';
import { today } from '../lib/env';

test('F7-01 Poser une date de rappel par la page, puis la retirer en vidant le champ', async ({ team }) => {
  const { nb, owner, editor } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Rappel', body: '' });
  await remindByPage(editor.page, n.id, '2031-07-14');
  await open(editor.page, `/notes/${n.id}`);
  expect((await readDetail(editor.page)).remindOn).toBe('2031-07-14');
  expect((await owner.api.note(n.id)).remind_on).toBe('2031-07-14');
  await remindByPage(editor.page, n.id, '2020-02-29');
  expect((await owner.api.note(n.id)).remind_on, 'une date passée est admise').toBe('2020-02-29');
  await remindByPage(editor.page, n.id, '');
  await open(editor.page, `/notes/${n.id}`);
  expect((await readDetail(editor.page)).remindOn ?? '').toBe('');
  expect((await owner.api.note(n.id)).remind_on).toBeNull();
});

test('F7-02 Une date invalide est refusée et ne change rien', async ({ team }) => {
  const { nb, owner, editor } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Dates', body: '', remind_on: '2030-01-01' });
  for (const bad of ['2027-02-30', '2027-13-01', '2027-1-5', '27-01-05', 'demain', '2027-01-05T10:00:00Z', '05/01/2027']) {
    await test.step(bad, async () => {
      await remindByPage(editor.page, n.id, bad);
      await expectFormError(editor.page);
    });
    const r = await owner.api.call('PATCH', `/api/notes/${n.id}`, { remind_on: bad });
    expect({ status: r.status, code: r.json?.error?.code }, bad).toEqual({ status: 400, code: 'invalid' });
  }
  expect((await owner.api.note(n.id)).remind_on).toBe('2030-01-01');
  expect((await owner.api.patchNote(n.id, { remind_on: '2028-02-29' })).remind_on, '29 février bissextile').toBe('2028-02-29');
});

test("F7-03 Mes rappels : tous mes carnets, par date puis identifiant, en retard si la date est avant aujourd'hui", async ({ account }) => {
  const a = await account();
  const other = await account();
  const nb1 = await a.api.createNotebook('Un');
  const nb2 = await other.api.createNotebook('Deux');
  await other.api.invite(nb2.id, a.email, 'reader');
  const nb3 = await other.api.createNotebook('Pas à moi');
  const mk = (nb: number, who: typeof a, remind_on: string | null) => who.api.createNote(nb, { title: `r ${remind_on}`, body: '', remind_on });
  const yesterday = await mk(nb1.id, a, today(-1));
  const todayNote = await mk(nb2.id, other, today());
  const tomorrow = await mk(nb1.id, a, today(1));
  const old = await mk(nb2.id, other, '2001-01-01');
  const sameA = await mk(nb1.id, a, '2035-06-01');
  const sameB = await mk(nb2.id, other, '2035-06-01');
  await mk(nb1.id, a, null);
  await mk(nb3.id, other, '2001-01-02');
  const expected = [
    [old.id, '2001-01-01', 'true'], [yesterday.id, today(-1), 'true'], [todayNote.id, today(), 'false'], [tomorrow.id, today(1), 'false'],
    [sameA.id, '2035-06-01', 'false'], [sameB.id, '2035-06-01', 'false'],
  ];
  await open(a.page, '/reminders');
  const rows = await readReminders(a.page);
  expect(rows.map((r) => [r.noteId, r.remindOn, r.overdue])).toEqual(expected);
  for (const r of rows) expect(r.href).toBe(`/notes/${r.noteId}`);
  const api = await a.api.reminders();
  expect(api.map((n) => [n.id, n.remind_on])).toEqual(expected.map(([id, d]) => [id, d]));
});

test('F7-04 Mes rappels du jeu importé : 50 par page, dans l\'ordre', async ({ imported, data }) => {
  const ana = await imported('ana');
  const expected = data.remindersOf(ana.id);
  expect(expected.length).toBeGreaterThan(50);
  const pages = await walk(ana.page, '/reminders', readReminders);
  expect(pages.map((p) => p.length)).toEqual([50, expected.length - 50]);
  const t = today();
  expect(pages.flat().map((r) => [r.noteId, r.remindOn, r.overdue])).toEqual(expected.map((n) => [n.id, n.remindOn, String(n.remindOn! < t)]));
  expect(idsOf(await ana.api.reminders())).toEqual(expected.map((n) => n.id));
  const first = await ana.api.list<ApiNote>('/api/reminders');
  expect(first.rows).toHaveLength(20);
  expect(typeof first.next_cursor).toBe('string');
});

test("F7-05 Les rappels d'un carnet quitté disparaissent de ma liste", async ({ team }) => {
  const { nb, owner, reader } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Rappel partagé', body: '', remind_on: '2032-03-03' });
  expect(idsOf(await reader.api.reminders())).toEqual([n.id]);
  await owner.api.removeMember(nb.id, reader.id);
  expect(await reader.api.reminders()).toEqual([]);
  await open(reader.page, '/reminders');
  expect(await readReminders(reader.page)).toEqual([]);
});
