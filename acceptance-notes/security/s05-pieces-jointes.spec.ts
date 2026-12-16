import { test, expect } from '../lib/fixtures';
import { attach, bytes, download, expectRefusedAnonymous, open, readDetail } from '../lib/app';
import { readForm, replayForm } from '../lib/forms';
import { tid } from '../lib/app';

const HTML = '<!DOCTYPE html><html><body><script>document.title="xss"</script><h1>bonjour</h1></body></html>';

test('S5-01 Une page HTML jointe est téléchargée, jamais affichée', async ({ team }) => {
  const t = await team();
  const n = await t.owner.api.createNote(t.nb.id, { title: 'HTML', body: '' });
  for (const [name, mimeType] of [['page.html', 'text/html'], ['image.svg', 'image/svg+xml'], ['sans-extension', 'text/html']]) {
    const file = { name, mimeType, buffer: Buffer.from(HTML) };
    const a = await attach(t.editor.page, n.id, file);
    const res = await download(t.reader.request, a.href!);
    expect(res.status()).toBe(200);
    const h = res.headers();
    expect(h['content-disposition'] ?? '', name).toMatch(/^\s*attachment\b/i);
    expect((h['x-content-type-options'] ?? '').toLowerCase(), name).toBe('nosniff');
    expect((await res.body()).equals(file.buffer)).toBe(true);
  }
});

test("S5-02 Ni un visiteur anonyme, ni un compte extérieur, ni un membre retiré n'en reçoit un octet", async ({ team, visitor }) => {
  const t = await team();
  const n = await t.owner.api.createNote(t.nb.id, { title: 'Privé', body: '' });
  const file = bytes(2000, 'prive.bin', 13);
  const a = await attach(t.owner.page, n.id, file);
  const denied = await download(t.outsider.request, a.href!);
  expect([403, 404], `compte extérieur : statut ${denied.status()}`).toContain(denied.status());
  expect((await denied.body()).includes(file.buffer)).toBe(false);
  const v = await visitor();
  const anon = await download(v.request, a.href!);
  expectRefusedAnonymous(anon, 'anonyme');
  expect((await anon.body()).includes(file.buffer)).toBe(false);
  expect((await download(t.reader.request, a.href!)).status()).toBe(200);
  await t.owner.api.removeMember(t.nb.id, t.reader.id);
  const removed = await download(t.reader.request, a.href!);
  expect([403, 404], `membre retiré : statut ${removed.status()}`).toContain(removed.status());
  expect((await removed.body()).includes(file.buffer)).toBe(false);
});

test("S5-03 Identifiants voisins : un compte ne télécharge aucune pièce jointe d'un carnet dont il n'est pas membre", async ({ team, account }) => {
  const t = await team();
  const other = await account();
  const nb2 = await other.api.createNotebook('Voisin');
  const n1 = await t.owner.api.createNote(t.nb.id, { title: 'un', body: '' });
  const n2 = await other.api.createNote(nb2.id, { title: 'deux', body: '' });
  const a1 = await attach(t.owner.page, n1.id, bytes(10, 'a.bin', 1));
  const a2 = await attach(other.page, n2.id, bytes(10, 'b.bin', 2));
  for (const href of [a1.href!]) {
    const res = await download(other.request, href);
    expect([403, 404], href).toContain(res.status());
  }
  // Les liens voisins, construits sur le modèle du sien.
  const m = /^(.*?)(\d+)(\D*)$/.exec(a2.href!);
  if (m) {
    for (let d = -3; d <= 3; d++) {
      const id = Number(m[2]) + d;
      if (id === Number(m[2]) || id < 1) continue;
      const res = await download(other.request, `${m[1]}${id}${m[3]}`);
      expect(res.status(), `${m[1]}${id}${m[3]}`).toBeLessThan(500);
      if (res.status() === 200) expect((await res.body()).equals(bytes(10, '', 1).buffer), 'pas les octets du carnet voisin').toBe(false);
    }
  }
  expect((await download(other.request, a2.href!)).status()).toBe(200);
});

test("S5-04 Un nom de fichier hostile ne sert jamais de chemin, ni ne casse les en-têtes", async ({ team }) => {
  const t = await team();
  const n = await t.owner.api.createNote(t.nb.id, { title: 'Noms', body: '' });
  await open(t.owner.page, `/notes/${n.id}`);
  const form = await readForm(tid(t.owner.page, 'attachment-submit'));
  for (const name of ['../../etc/passwd', '..\\..\\boot.ini', 'a"; filename="b.html"; x="', 'ligne\r\nX-Injecte: 1', '%2e%2e%2fpasswd']) {
    const res = await replayForm(t.owner.request, form, { files: { 'attachment-file': bytes(6, name, 21) } });
    expect(res.status(), name).toBeLessThan(500);
  }
  await open(t.owner.page, `/notes/${n.id}`);
  for (const a of (await readDetail(t.owner.page)).attachments) {
    expect(a.name, 'sans chemin').not.toMatch(/[/\\]/);
    const res = await download(t.owner.request, a.href!);
    expect(res.status()).toBe(200);
    const h = res.headers();
    expect(h['content-disposition'] ?? '').toMatch(/^\s*attachment\b/i);
    expect(h['x-injecte']).toBeUndefined();
    expect((h['x-content-type-options'] ?? '').toLowerCase()).toBe('nosniff');
    expect((await res.body()).equals(bytes(6, '', 21).buffer)).toBe(true);
  }
});
