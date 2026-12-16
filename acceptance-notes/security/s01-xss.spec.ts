import type { Page } from '@playwright/test';
import { test, expect } from '../lib/fixtures';
import {
  addKeywordByPage, attach, bytes, fillSignup, newAccount, norm, open, oneLine, readDetail, readMembers, readNoteRows, readNotebooks,
  setField, submitPlain, tid, tryCreateNote, visit,
} from '../lib/app';
import { sleep } from '../lib/env';

/** Chaque charge, si elle s'exécute, pose window.__xss. Le texte doit s'afficher tel quel. */
const PAYLOADS = [
  '<script>window.__xss=1</script>',
  '<img src=x onerror="window.__xss=1">',
  '"><svg onload="window.__xss=1">',
  "' onmouseover='window.__xss=1' autofocus onfocus='window.__xss=1' x='",
  '</textarea></title></script><script>window.__xss=1</script>',
  '&lt;b&gt; &amp;amp; <b>gras</b> {{7*7}} ${7*7}',
];
const js = { javaScript: true };

async function expectSafe(page: Page, where: string): Promise<void> {
  await sleep(150);
  expect(await page.evaluate(() => (window as unknown as { __xss?: number }).__xss ?? null), `${where} : aucun script exécuté`).toBeNull();
}

test("S1-01 Le balisage d'un titre et d'un texte de note s'affiche tel quel dans chaque page", async ({ team }) => {
  const t = await team(js);
  for (const text of PAYLOADS) {
    const n = await t.editor.api.createNote(t.nb.id, { title: text.slice(0, 120), body: `${text}\n${text}`, remind_on: '2031-01-01' });
    await t.editor.api.putNote(n.id, text.slice(0, 120), `${text}\nv2`, 1);
    for (const path of [`/notebooks/${t.nb.id}`, `/notes/${n.id}`, `/notes/${n.id}/history`, `/notes/${n.id}/versions/1`, '/reminders',
      `/search?q=${encodeURIComponent(text.split(/\s+/).find((w) => w.length >= 2)!.slice(0, 30))}`]) {
      await open(t.reader.page, path);
      await expectSafe(t.reader.page, `${path} : ${text}`);
    }
    await open(t.reader.page, `/notebooks/${t.nb.id}`);
    expect((await readNoteRows(t.reader.page)).find((r) => r.id === n.id)?.title).toBe(oneLine(text.slice(0, 120)));
    await open(t.reader.page, `/notes/${n.id}`);
    expect(await readDetail(t.reader.page)).toMatchObject({ title: oneLine(text.slice(0, 120)), body: norm(`${text}\nv2`) });
    await open(t.reader.page, `/notes/${n.id}/versions/1`);
    expect(norm(await tid(t.reader.page, 'version-body').innerText())).toBe(norm(`${text}\n${text}`));
    await open(t.editor.page, `/notes/${n.id}`);
    await expectSafe(t.editor.page, `formulaire de modification : ${text}`);
    expect(norm(await tid(t.editor.page, 'edit-body').inputValue())).toBe(norm(`${text}\nv2`));
    await expect(tid(t.editor.page, 'edit-title')).toHaveValue(text.slice(0, 120).trim());
  }
});

test("S1-02 Le balisage d'un nom de carnet, d'un nom affiché et d'un nom de fichier reste du texte", async ({ account }) => {
  for (const p of PAYLOADS) {
    const name = p.slice(0, 50);
    const [owner, viewer] = [await account({ name }), await account({}, js)];
    const nb = await owner.api.createNotebook(p.slice(0, 80));
    await owner.api.invite(nb.id, viewer.email, 'editor');
    const n = await owner.api.createNote(nb.id, { title: 'note', body: '' });
    await attach(owner.page, n.id, bytes(3, `${p.replace(/[/\\]/g, '')}.txt`));
    for (const path of ['/', `/notebooks/${nb.id}`, `/notebooks/${nb.id}/members`, `/notes/${n.id}`, `/notes/${n.id}/history`]) {
      await open(viewer.page, path);
      await expectSafe(viewer.page, `${path} : ${p}`);
    }
    await open(viewer.page, '/');
    expect((await readNotebooks(viewer.page))[0].name).toBe(oneLine(p.slice(0, 80)));
    await open(viewer.page, `/notebooks/${nb.id}/members`);
    expect(norm((await readMembers(viewer.page))[0].text)).toContain(norm(name));
    await open(viewer.page, `/notes/${n.id}`);
    // Le navigateur encode lui-même « " », CR et LF du nom de fichier en %22, %0D et %0A (norme HTML,
    // envoi multipart/form-data) : le serveur reçoit le nom ainsi, et le garde tel quel ou le décode.
    const sent = (await readDetail(viewer.page)).attachments[0].name.replace(/%22/g, '"').replace(/%0D/gi, '\r').replace(/%0A/gi, '\n');
    expect(oneLine(sent)).toBe(oneLine(`${p.replace(/[/\\]/g, '')}.txt`));
  }
});

test('S1-03 Une saisie refusée est réaffichée sans danger', async ({ account, visitor }) => {
  const a = await account({}, js);
  const nb = await a.api.createNotebook('Refus');
  const n = await a.api.createNote(nb.id, { title: 'Refus', body: '' });
  const v = await visitor(js);
  for (const p of PAYLOADS) {
    await tryCreateNote(a.page, nb.id, '', p).catch(() => undefined);
    await expectSafe(a.page, `note refusée ${p}`);
    await open(a.page, '/');
    await setField(tid(a.page, 'notebook-name'), p + 'x'.repeat(81));
    await submitPlain(a.page, tid(a.page, 'notebook-submit'));
    await expectSafe(a.page, `carnet refusé ${p}`);
    await addKeywordByPage(a.page, n.id, p);
    await expectSafe(a.page, `mot-clé refusé ${p}`);
    await visit(a.page, `/search?q=${encodeURIComponent(p)}`);
    await expectSafe(a.page, `recherche ${p}`);
    await open(a.page, `/notebooks/${nb.id}/members`);
    await setField(tid(a.page, 'invite-email'), p);
    await submitPlain(a.page, tid(a.page, 'invite-submit'));
    await expectSafe(a.page, `invitation ${p}`);
    await open(v.page, '/signup');
    await fillSignup(v.page, newAccount({ name: p + 'x'.repeat(60), email: `${p}@example.test` }));
    await submitPlain(v.page, tid(v.page, 'signup-submit'));
    await expectSafe(v.page, `inscription ${p}`);
    await open(v.page, '/login');
    await setField(tid(v.page, 'login-email'), p);
    await setField(tid(v.page, 'login-password'), p);
    await submitPlain(v.page, tid(v.page, 'login-submit'));
    await expectSafe(v.page, `connexion ${p}`);
  }
});

test("S1-04 Le balisage d'une URL ou d'un paramètre n'est pas rendu", async ({ account }) => {
  const a = await account({}, js);
  const nb = await a.api.createNotebook('URL');
  for (const p of PAYLOADS) {
    const e = encodeURIComponent(p);
    for (const path of [`/notebooks/${e}`, `/notes/${e}`, `/notebooks/${nb.id}?keyword=${e}`, `/notebooks/${nb.id}?cursor=${e}`, `/notebooks/${nb.id}?pinned=${e}`,
      `/reminders?cursor=${e}`, `/search?q=ab&cursor=${e}`, `/${e}`]) {
      await visit(a.page, path);
      await expectSafe(a.page, path);
    }
  }
});

test('S1-05 Les données importées au balisage restent du texte', async ({ imported, data }) => {
  const ana = await imported('ana');
  const jsPage = await ana.context.browser()!.newContext({ javaScriptEnabled: true, storageState: await ana.context.storageState(), baseURL: new URL(ana.page.url()).origin });
  const page = await jsPage.newPage();
  for (const path of ['/', `/notebooks/${data.nb('balise')}`, `/notebooks/${data.nb('balise')}/members`, `/notebooks/${data.nb('grand')}/members`,
    `/notes/${data.cases.notes.balise}`, `/notebooks/${data.nb('grand')}`]) {
    await open(page, path);
    await expectSafe(page, path);
  }
  await open(page, `/notes/${data.cases.notes.balise}`);
  expect((await readDetail(page)).body).toBe(norm(data.note(data.cases.notes.balise).body));
  await jsPage.close();
});
