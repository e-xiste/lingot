import type { APIResponse } from '@playwright/test';
import { test, expect, type Actor } from '../lib/fixtures';
import { MAX_BYTES, attach, bytes, download, expectFormError, open, readDetail, submit, tid, tryAttach } from '../lib/app';
import { readForm, replayForm, type FilePart } from '../lib/forms';

/** Le téléchargement rend exactement les octets envoyés, avec les en-têtes du contrat. */
async function expectDownload(who: Actor, href: string, file: FilePart): Promise<void> {
  const res = await download(who.request, href);
  expect(res.status(), `GET ${href}`).toBe(200);
  const h = res.headers();
  expect(h['content-disposition'] ?? '', 'Content-Disposition: attachment').toMatch(/^\s*attachment\b/i);
  expect((h['x-content-type-options'] ?? '').toLowerCase(), 'X-Content-Type-Options').toBe('nosniff');
  const body = await res.body();
  expect(body.length, 'taille rendue').toBe(file.buffer.length);
  expect(body.equals(file.buffer), "octets rendus à l'identique").toBe(true);
}

/** Envoie un fichier par le formulaire de la note, par une requête écrite à la main (nom de fichier libre). */
async function sendFile(who: Actor, noteId: number, file: FilePart): Promise<APIResponse> {
  await open(who.page, `/notes/${noteId}`);
  return replayForm(who.request, await readForm(tid(who.page, 'attachment-submit')), { files: { 'attachment-file': file } });
}

/**
 * Un envoi refusé : form-error affiché ou statut 413, jamais d'erreur du serveur.
 * Défaut corrigé le 26 décembre 2026 (docs/08) : le cahier (2.4) demande un
 * form-error sur « la page affichée » après un refus ; une redirection 303
 * vers une page qui le montre y satisfait. On suit donc la redirection, avec
 * les cookies du navigateur, et on exige le form-error sur la page atteinte.
 */
async function expectRefusedUpload(who: Actor, res: APIResponse, label: string): Promise<void> {
  expect(res.status(), `${label} : statut`).toBeLessThan(500);
  if (res.status() === 413) return;
  let body = await res.text();
  if (res.status() === 303) {
    const to = new URL(res.headers()['location'] ?? '/', res.url()).href;
    const shown = await who.request.get(to, { failOnStatusCode: false });
    expect(shown.status(), `${label} : page affichée après la redirection`).toBeLessThan(400);
    body = await shown.text();
  }
  expect(body, `${label} : form-error`).toMatch(/data-testid=["']?form-error["']?[^>]*>\s*[^<\s]/);
}

test('F9-01 Joindre un fichier par la page : ligne, nom, taille, lien, et octets rendus à l\'identique', async ({ team }) => {
  const { nb, owner, editor, reader } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'PJ', body: '' });
  const file = bytes(70_000, 'données.bin', 7);
  const a = await attach(editor.page, n.id, file);
  expect(a).toMatchObject({ name: 'données.bin', bytes: 70_000, removable: true });
  expect(a.href).not.toBeNull();
  for (const who of [owner, editor, reader]) await expectDownload(who, a.href!, file);
  expect((await owner.api.note(n.id)).attachment_count).toBe(1);
});

test('F9-02 Le nom est celui du fichier envoyé, sans son chemin', async ({ team }) => {
  const { nb, owner } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Noms', body: '' });
  const cases: [string, string][] = [
    ['dossier/sous/note.txt', 'note.txt'], ['C:\\Users\\ana\\rapport.txt', 'rapport.txt'], ['mixte\\a/b\\fin.csv', 'fin.csv'],
    ['résumé été 2027.pdf', 'résumé été 2027.pdf'], ['<img src=x onerror=alert(1)>.txt', '<img src=x onerror=alert(1)>.txt'],
  ];
  for (const [sent] of cases) {
    const res = await sendFile(owner, n.id, bytes(5, sent));
    expect(res.status(), sent).toBeLessThan(400);
  }
  await open(owner.page, `/notes/${n.id}`);
  const rows = (await readDetail(owner.page)).attachments;
  expect(rows.map((r) => r.name)).toEqual(cases.map(([, kept]) => kept));
  for (const r of rows) await expectDownload(owner, r.href!, bytes(5, ''));
});

test('F9-03 De 1 octet à 2 Mio : un fichier vide ou trop gros est refusé, et rien n\'est enregistré', async ({ team }) => {
  test.setTimeout(120_000);
  const { nb, owner, editor } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Tailles', body: '' });
  await expectRefusedUpload(editor, await sendFile(editor, n.id, bytes(0, 'vide.txt')), 'fichier vide');
  await expectRefusedUpload(editor, await sendFile(editor, n.id, bytes(MAX_BYTES + 1, 'gros.bin', 3)), '2 Mio + 1');
  expect((await owner.api.note(n.id)).attachment_count).toBe(0);
  const one = await attach(editor.page, n.id, bytes(1, 'un.bin', 5));
  expect(one.bytes).toBe(1);
  const max = bytes(MAX_BYTES, 'max.bin', 9);
  const big = await attach(editor.page, n.id, max);
  expect(big.bytes).toBe(MAX_BYTES);
  await expectDownload(owner, big.href!, max);
  await tryAttach(editor.page, n.id, bytes(MAX_BYTES + 1, 'encore.bin', 4)).catch(() => undefined);
  expect((await owner.api.note(n.id)).attachment_count).toBe(2);
});

test('F9-04 Une note porte au plus 10 pièces jointes ; elles sont dans l\'ordre d\'ajout', async ({ team }) => {
  const { nb, owner, editor } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Dix', body: '' });
  const names = ['z.txt', 'a.txt', 'm.txt', 'b.txt', '1.txt', 'é.txt', 'c.txt', 'y.txt', 'k.txt', 'd.txt'];
  for (const [i, name] of names.entries()) expect((await sendFile(editor, n.id, bytes(10 + i, name))).status()).toBeLessThan(400);
  await open(editor.page, `/notes/${n.id}`);
  const rows = (await readDetail(editor.page)).attachments;
  expect(rows.map((r) => [r.name, r.bytes])).toEqual(names.map((name, i) => [name, 10 + i]));
  await expectRefusedUpload(editor, await sendFile(editor, n.id, bytes(3, 'onzieme.txt')), 'onzième');
  await tryAttach(editor.page, n.id, bytes(3, 'onzieme.txt'));
  await expectFormError(editor.page);
  expect((await owner.api.note(n.id)).attachment_count).toBe(10);
});

test('F9-05 Retirer une pièce jointe : elle disparaît et ne se télécharge plus', async ({ team }) => {
  const { nb, owner, editor } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Retrait', body: '' });
  const keep = await attach(editor.page, n.id, bytes(4, 'garde.txt'));
  const gone = await attach(editor.page, n.id, bytes(4, 'part.txt', 2));
  await open(editor.page, `/notes/${n.id}`);
  const row = editor.page.locator(`[data-testid="attachment"][data-attachment-id="${gone.id}"]`);
  await submit(editor.page, row.getByTestId('attachment-remove'));
  await open(editor.page, `/notes/${n.id}`);
  expect((await readDetail(editor.page)).attachments.map((a) => a.id)).toEqual([keep.id]);
  expect([403, 404]).toContain((await download(owner.request, gone.href!)).status());
  expect((await download(owner.request, keep.href!)).status()).toBe(200);
  expect((await owner.api.note(n.id)).attachment_count).toBe(1);
});

test('F9-06 Le nom a de 1 à 255 caractères, en points de code', async ({ team }) => {
  const { nb, owner } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Longueur', body: '' });
  const ok = `${'é'.repeat(251)}.txt`;
  expect((await sendFile(owner, n.id, bytes(2, ok))).status()).toBeLessThan(400);
  await expectRefusedUpload(owner, await sendFile(owner, n.id, bytes(2, `${'é'.repeat(252)}.txt`)), '256 caractères');
  await expectRefusedUpload(owner, await sendFile(owner, n.id, bytes(2, `dossier/${'🚲'.repeat(256)}`)), '256 émojis après le chemin');
  await open(owner.page, `/notes/${n.id}`);
  expect((await readDetail(owner.page)).attachments.map((a) => a.name)).toEqual([ok]);
});

test('F9-07 Supprimer la note supprime ses pièces jointes', async ({ team }) => {
  const { nb, owner, editor } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Avec PJ', body: '' });
  const a = await attach(editor.page, n.id, bytes(100, 'a.bin'));
  await owner.api.deleteNote(n.id);
  expect([403, 404]).toContain((await download(owner.request, a.href!)).status());
  const n2 = await owner.api.createNote(nb.id, { title: 'Carnet supprimé', body: '' });
  const b = await attach(editor.page, n2.id, bytes(100, 'b.bin'));
  await owner.api.deleteNotebook(nb.id);
  expect([403, 404]).toContain((await download(owner.request, b.href!)).status());
});

test('F9-08 Le reader voit et télécharge les pièces jointes, sans pouvoir en joindre ni en retirer', async ({ team }) => {
  const { nb, owner, reader } = await team();
  const n = await owner.api.createNote(nb.id, { title: 'Lecture', body: '' });
  const file = bytes(300, 'lecture.bin', 11);
  await attach(owner.page, n.id, file);
  await open(reader.page, `/notes/${n.id}`);
  const d = await readDetail(reader.page);
  expect(d.attachments.map((a) => [a.name, a.bytes, a.removable])).toEqual([['lecture.bin', 300, false]]);
  for (const id of ['attachment-file', 'attachment-submit', 'attachment-remove']) await expect(tid(reader.page, id)).toHaveCount(0);
  await expectDownload(reader, d.attachments[0].href!, file);
});
