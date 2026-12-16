import { test, expect } from '../lib/fixtures';
import { createNoteByPage, open, readDetail, readNoteRows, rowIds, visit } from '../lib/app';
import { idsOf } from '../lib/api';
import { uid } from '../lib/env';

/** Textes qui cassent une requête construite par concaténation. Ils doivent être enregistrés et cherchés tels quels. */
const HOSTILE = [
  "Robert'); DROP TABLE notes;--", "' OR '1'='1", '" OR ""="', "\\'; SELECT 1; --", '%_%', '*', "1' AND SLEEP(5)--", '${7*7} #{7*7} {{7*7}}', '\u0000nul',
];

test('S3-01 Les textes hostiles sont enregistrés et relus tels quels', async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook(HOSTILE[0]);
  for (const text of HOSTILE.filter((t) => !t.includes('\u0000'))) {
    const id = await createNoteByPage(a.page, nb.id, text, text);
    expect(await readDetail(a.page)).toMatchObject({ id, title: text.trim(), body: text.trim() });
    const kw = await a.api.patchNote(id, { keywords: ['ok'] });
    expect(kw.title).toBe(text.trim());
  }
  expect((await a.api.notebook(nb.id)).name).toBe(HOSTILE[0]);
  const r = await a.api.call('POST', `/api/notebooks/${nb.id}/notes`, { title: 'nul', body: 'a\u0000b' });
  expect(r.status, 'un caractère nul : accepté ou refusé, sans erreur du serveur').toBeLessThan(500);
});

test("S3-02 Une recherche hostile ne trouve que ce qui contient le terme, et jamais d'erreur du serveur", async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('Recherche hostile');
  const w = `qz${uid()}`;
  const target = await a.api.createNote(nb.id, { title: `${w} cible`, body: "l'apostrophe ' OR '1'='1" });
  await a.api.createNote(nb.id, { title: `${w} autre`, body: 'rien' });
  expect(idsOf(await a.api.search(`${w} '1'='1`))).toEqual([target.id]);
  for (const term of HOSTILE.filter((t) => t.replace(/\s/g, '').length >= 2)) {
    const r = await a.api.call('GET', `/api/search?q=${encodeURIComponent(term)}`);
    expect([200, 400], term).toContain(r.status);
    for (const n of r.json?.rows ?? []) expect(`${n.title}\n${n.body}`.toLowerCase(), term).toContain(term.split(/\s+/)[0].toLowerCase());
    expect(await visit(a.page, `/search?q=${encodeURIComponent(term)}`), term).toBeLessThan(500);
  }
  await open(a.page, `/search?q=${encodeURIComponent(`${w} %_%`)}`);
  expect(rowIds(await readNoteRows(a.page))).toEqual([]);
});

test("S3-03 Des identifiants et des paramètres hostiles dans l'URL ne provoquent pas d'erreur du serveur", async ({ account }) => {
  const a = await account();
  const nb = await a.api.createNotebook('URL');
  const n = await a.api.createNote(nb.id, { title: 'x', body: '' });
  const bad = ["1'", '1 OR 1=1', '-1', '0', '1.5', '99999999999999999999999', 'abc', '%27', '1;DROP', '0x10'];
  for (const b of bad) {
    const e = encodeURIComponent(b);
    for (const path of [`/api/notebooks/${e}`, `/api/notes/${e}`, `/api/notes/${n.id}/versions/${e}/restore`, `/api/notebooks/${nb.id}/members/${e}`,
      `/api/notebooks/${nb.id}/notes?limit=${e}`, `/api/notebooks/${nb.id}/notes?keyword=${e}`, `/api/notebooks/${nb.id}/notes?pinned=${e}`]) {
      const method = path.endsWith('/restore') ? 'POST' : 'GET';
      const r = await a.api.call(method, path);
      expect(r.status, `${method} ${path}`).toBeLessThan(500);
    }
    for (const path of [`/notebooks/${e}`, `/notes/${e}`, `/notes/${n.id}/versions/${e}`, `/notebooks/${nb.id}?keyword=${e}`, `/notebooks/${nb.id}?pinned=${e}`]) {
      expect(await visit(a.page, path), path).toBeLessThan(500);
    }
  }
  expect((await a.api.notebook(nb.id)).note_count).toBe(1);
});
