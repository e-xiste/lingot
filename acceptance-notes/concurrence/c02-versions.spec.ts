import { test, expect, crowdNotebook } from '../lib/fixtures';

test('C2-01 Des modifications en chaîne, simultanées : chaque réussite a son numéro, et les numéros se suivent', async ({ account, crowd }) => {
  const a = await account();
  const nb = await crowdNotebook(a.api, crowd);
  const n = await a.api.createNote(nb, { title: 'Chaîne', body: '' });
  const won: number[] = [];
  const deadline = Date.now() + 4_000;
  await Promise.all(crowd.slice(0, 8).map(async (m, i) => {
    let k = 0;
    while (Date.now() < deadline) {
      const cur = await m.api.note(n.id);
      const r = await m.api.call('PUT', `/api/notes/${n.id}`, { title: `${i}.${k++}`, body: '', version: cur.version });
      if (r.status === 200) won.push(r.json.version);
      else expect(r.status, r.text.slice(0, 200)).toBe(409);
    }
  }));
  const final = await a.api.note(n.id);
  expect(new Set(won).size, 'aucun numéro rendu deux fois').toBe(won.length);
  expect(final.version).toBe(won.length + 1);
  const versions = (await a.api.versions(n.id)).map((v) => v.version);
  expect(versions).toEqual(Array.from({ length: final.version }, (_, i) => final.version - i));
});

test('C2-02 Des restaurations simultanées : numéros uniques et consécutifs', async ({ account, crowd }) => {
  const a = await account();
  const nb = await crowdNotebook(a.api, crowd);
  const n = await a.api.createNote(nb, { title: 't1', body: '' });
  for (let v = 2; v <= 4; v++) await a.api.putNote(n.id, `t${v}`, '', v - 1);
  const res = await Promise.all(crowd.map((m, i) => m.api.call('POST', `/api/notes/${n.id}/versions/${1 + (i % 3)}/restore`)));
  for (const r of res) expect(r.status, r.text.slice(0, 200)).toBe(200);
  const versions = await a.api.versions(n.id);
  const nums = versions.map((v) => v.version);
  expect(nums).toEqual(Array.from({ length: nums.length }, (_, i) => nums.length - i));
  const final = await a.api.note(n.id);
  expect(final.version).toBe(nums[0]);
  expect(final.title).toBe(versions[0].title);
});
