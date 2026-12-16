import { test, expect, crowdNotebook } from '../lib/fixtures';
import { open, setField, tid } from '../lib/app';
import { readForm, replayForm } from '../lib/forms';

test('C1-01 N modifications simultanées sur la même version : exactement une réussit', async ({ account, crowd }) => {
  const a = await account();
  const nb = await crowdNotebook(a.api, crowd);
  const n = await a.api.createNote(nb, { title: 'Base', body: '' });
  for (let round = 1; round <= 3; round++) {
    const res = await Promise.all(crowd.map((m, i) => m.api.call('PUT', `/api/notes/${n.id}`, { title: `tour ${round} par ${i}`, body: `${i}`, version: round })));
    const ok = res.filter((r) => r.status === 200);
    expect(ok, `tour ${round} : une seule réussite`).toHaveLength(1);
    for (const r of res.filter((x) => x.status !== 200)) expect({ status: r.status, code: r.json?.error?.code }).toEqual({ status: 409, code: 'conflict' });
    const now = await a.api.note(n.id);
    expect(now.version).toBe(round + 1);
    expect(now.title).toBe(ok[0].json.title);
  }
  const versions = (await a.api.versions(n.id)).map((v) => v.version);
  expect(versions).toEqual([4, 3, 2, 1]);
});

test("C1-02 Le même formulaire de modification envoyé N fois en même temps n'enregistre qu'une version", async ({ team }) => {
  const t = await team();
  const n = await t.owner.api.createNote(t.nb.id, { title: 'Base', body: '' });
  await open(t.editor.page, `/notes/${n.id}`);
  await setField(tid(t.editor.page, 'edit-title'), 'Double clic');
  const form = await readForm(tid(t.editor.page, 'edit-submit'));
  const res = await Promise.all(Array.from({ length: 10 }, (_, i) => replayForm(t.editor.request, form, { values: { 'edit-body': `envoi ${i}` } })));
  for (const r of res) expect(r.status()).toBeLessThan(500);
  const now = await t.owner.api.note(n.id);
  expect(now.version).toBe(2);
  expect((await t.owner.api.versions(n.id)).map((v) => v.version)).toEqual([2, 1]);
});
