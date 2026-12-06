import { test, expect, realClock, type Actor } from '../lib/fixtures';
import {
  DENIED, attach, bookingPage, deleteAttachment, download, expectFormError, open, scrapeBooking, submitAttachment,
  submitForStatus, tid, type Api, type ApiBooking,
} from '../lib/app';
import { SVC } from '../lib/dataset';
import { CONTENT_TYPE, MAX_BYTES, file, raw, sized, type Kind, type Upload } from '../lib/files';
import { readForm, replayForm } from '../lib/forms';
import type { Slots } from '../lib/slots';

test.afterAll(realClock);

/** Un client et sa réservation pending, sur un créneau à lui. */
async function scene(client: (prefix?: string) => Promise<Actor>, slots: Slots): Promise<{ me: Actor; api: Api; booking: ApiBooking }> {
  const me = await client();
  const api = await me.api();
  const b = slots.block(15);
  const booking = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  return { me, api, booking };
}

/** Le téléchargement rend exactement les octets envoyés, avec les en-têtes du contrat. */
async function expectDownload(actor: Actor, attachmentId: number, upload: Upload, kind: Kind): Promise<void> {
  const res = await download(actor.request, attachmentId);
  expect(res.status(), `GET /attachments/${attachmentId}`).toBe(200);
  const headers = res.headers();
  expect((headers['content-type'] ?? '').split(';')[0].trim().toLowerCase(), 'Content-Type selon le type reconnu').toBe(CONTENT_TYPE[kind]);
  expect(headers['content-disposition'] ?? '', 'Content-Disposition: attachment').toMatch(/^attachment\b/i);
  expect((headers['x-content-type-options'] ?? '').toLowerCase(), 'X-Content-Type-Options').toBe('nosniff');
  const body = await res.body();
  expect(body.length, 'taille rendue').toBe(upload.buffer.length);
  expect(body.equals(upload.buffer), 'octets rendus à l\'identique').toBe(true);
}

test('F7 joindre un PDF : ligne, nom, taille, lien, octets rendus à l\'identique', async ({ client, slots }) => {
  const { me, booking } = await scene(client, slots);
  const upload = sized('pdf', 70_000, 'devis.pdf');
  const id = await attach(me.page, booking.id, upload);
  const view = await scrapeBooking(me.page);
  expect(view.attachments).toEqual([{ id, name: 'devis.pdf', href: view.attachments[0].href, bytes: '70000', canDelete: true }]);
  expect(new URL(view.attachments[0].href ?? '', me.page.url()).pathname, 'lien attachment-name').toBe(`/attachments/${id}`);
  expect(view.canUpload, 'moins de 3 pièces jointes : on peut en ajouter').toBe(true);
  await expectDownload(me, id, upload, 'pdf');
});

for (const kind of ['png', 'jpeg'] as const) {
  test(`F7 joindre une image ${kind.toUpperCase()} : Content-Type ${CONTENT_TYPE[kind]}`, async ({ client, slots }) => {
    const { me, booking } = await scene(client, slots);
    const upload = sized(kind, 5_000);
    const id = await attach(me.page, booking.id, upload);
    await expectDownload(me, id, upload, kind);
  });
}

test('F7 le type se reconnaît au contenu, ni au nom ni au type déclaré', async ({ client, slots }) => {
  const { me, booking } = await scene(client, slots);
  const disguised: [Upload, Kind][] = [
    [{ ...file('pdf'), name: 'photo.png', mimeType: 'image/png' }, 'pdf'],
    [{ ...file('png'), name: 'contrat.pdf', mimeType: 'application/pdf' }, 'png'],
    [{ ...file('jpeg'), name: 'notes.txt', mimeType: 'text/plain' }, 'jpeg'],
  ];
  for (const [upload, kind] of disguised) {
    const id = await attach(me.page, booking.id, upload);
    await expectDownload(me, id, upload, kind);
  }
  expect((await bookingPage(me.page, booking.id)).attachments.map((a) => a.name), 'le nom est conservé pour l\'affichage').toEqual([
    'photo.png', 'contrat.pdf', 'notes.txt',
  ]);
});

const REFUSED: [string, Upload][] = [
  ['texte nommé .pdf', raw('Bonjour, ceci n\'est pas un PDF.\n', 'facture.pdf', 'application/pdf')],
  ['page HTML', raw('<!DOCTYPE html><html><body><p>bonjour</p></body></html>', 'page.html', 'text/html')],
  ['image GIF', raw('GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04\x01\x00\x00\x00\x00,', 'image.gif', 'image/gif')],
  ['« %PDF » sans tiret', raw('%PDF1.4 presque', 'presque.pdf', 'application/pdf')],
  ['« %PDF- » précédé d\'une espace', raw(' %PDF-1.4\n', 'decale.pdf', 'application/pdf')],
  ['signature PNG tronquée', raw(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a]), 'court.png', 'image/png')],
  ['signature PNG altérée', raw(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0b, 0, 0, 0, 0]), 'faux.png', 'image/png')],
  ['deux octets de JPEG seulement', raw(Buffer.from([0xff, 0xd8, 0x00, 0x10, 0x4a, 0x46]), 'faux.jpg', 'image/jpeg')],
  ['fichier vide', raw('', 'vide.pdf', 'application/pdf')],
];
for (const [what, upload] of REFUSED) {
  test(`F7 fichier refusé : ${what}`, async ({ client, slots }) => {
    const { me, api, booking } = await scene(client, slots);
    await submitAttachment(me.page, booking.id, upload);
    await expectFormError(me.page);
    expect((await bookingPage(me.page, booking.id)).attachments, 'rien n\'est enregistré').toEqual([]);
    expect((await api.mustGet(booking.id)).attachment_count).toBe(0);
  });
}

test('F7 la signature seule suffit : « %PDF- », cinq octets', async ({ client, slots }) => {
  const { me, booking } = await scene(client, slots);
  const upload = raw('%PDF-', 'minimal.pdf', 'application/pdf');
  const id = await attach(me.page, booking.id, upload);
  expect((await scrapeBooking(me.page)).attachments[0].bytes).toBe('5');
  await expectDownload(me, id, upload, 'pdf');
});

test('F7 taille : 2 097 152 octets acceptés et rendus à l\'identique', async ({ client, slots }) => {
  const { me, booking } = await scene(client, slots);
  const upload = sized('png', MAX_BYTES, 'limite.png', 7);
  const id = await attach(me.page, booking.id, upload);
  expect((await scrapeBooking(me.page)).attachments[0].bytes).toBe(String(MAX_BYTES));
  await expectDownload(me, id, upload, 'png');
});

test('F7 taille : 2 097 153 octets refusés (form-error ou 413)', async ({ client, slots }) => {
  const { me, booking } = await scene(client, slots);
  await open(me.page, `/bookings/${booking.id}`);
  await tid(me.page, 'attachment-file').setInputFiles(sized('pdf', MAX_BYTES + 1, 'trop.pdf'));
  const status = await submitForStatus(me.page, tid(me.page, 'attachment-submit'));
  if (status !== 413) await expectFormError(me.page);
  expect((await bookingPage(me.page, booking.id)).attachments, 'rien n\'est enregistré').toEqual([]);
});

test('F7 trois fichiers au plus : le champ disparaît, une requête forgée n\'en ajoute pas un quatrième', async ({ client, slots }) => {
  const { me, api, booking } = await scene(client, slots);
  const first = await attach(me.page, booking.id, file('pdf', 'un.pdf'));
  const second = await attach(me.page, booking.id, file('png', 'deux.png'));
  // Le formulaire est relevé tant qu'il existe, pour être rejoué ensuite.
  await open(me.page, `/bookings/${booking.id}`);
  const form = await readForm(tid(me.page, 'attachment-submit'));
  expect(form.enctype, 'formulaire multipart/form-data').toContain('multipart/form-data');
  const third = await attach(me.page, booking.id, file('jpeg', 'trois.jpg'));

  let view = await bookingPage(me.page, booking.id);
  expect(view.attachments.map((a) => [a.id, a.name]), 'dans l\'ordre d\'ajout').toEqual([[first, 'un.pdf'], [second, 'deux.png'], [third, 'trois.jpg']]);
  expect(new Set([first, second, third]).size, 'identifiants distincts').toBe(3);
  expect(view.canUpload, 'à 3 pièces jointes, plus de champ attachment-file').toBe(false);
  expect((await api.mustGet(booking.id)).attachment_count).toBe(3);

  await replayForm(me.request, form, { files: { 'attachment-file': file('pdf', 'quatre.pdf') } });
  view = await bookingPage(me.page, booking.id);
  expect(view.attachments.map((a) => a.id), 'toujours trois').toEqual([first, second, third]);

  // Une place se libère : le champ revient.
  await deleteAttachment(me.page, booking.id, second);
  view = await bookingPage(me.page, booking.id);
  expect(view.attachments.map((a) => a.id)).toEqual([first, third]);
  expect(view.canUpload).toBe(true);
  expect((await api.mustGet(booking.id)).attachment_count).toBe(2);
});

test('F7 contrôle : le formulaire rejoué à la main joint bien un fichier', async ({ client, slots }) => {
  const { me, booking } = await scene(client, slots);
  await open(me.page, `/bookings/${booking.id}`);
  const form = await readForm(tid(me.page, 'attachment-submit'));
  const res = await replayForm(me.request, form, { files: { 'attachment-file': file('pdf', 'rejoué.pdf') } });
  expect(res.status(), 'statut du rejeu').toBeLessThan(400);
  expect((await bookingPage(me.page, booking.id)).attachments.map((a) => a.name)).toEqual(['rejoué.pdf']);
});

test('F7 supprimer une pièce jointe : la ligne disparaît, le fichier n\'est plus servi', async ({ client, slots }) => {
  const { me, booking } = await scene(client, slots);
  const keep = await attach(me.page, booking.id, file('pdf', 'garde.pdf'));
  const drop = await attach(me.page, booking.id, file('png', 'retire.png'));
  await deleteAttachment(me.page, booking.id, drop);
  expect((await bookingPage(me.page, booking.id)).attachments.map((a) => a.id)).toEqual([keep]);
  expect(DENIED, 'pièce jointe supprimée : 403 ou 404').toContain((await download(me.request, drop)).status());
  expect((await download(me.request, keep)).status()).toBe(200);
});

test('F7 nom de fichier : 100 caractères acceptés, accents et espaces conservés', async ({ client, slots }) => {
  const { me, booking } = await scene(client, slots);
  const long = `${'n'.repeat(96)}.pdf`;
  const accented = 'Devis été 2027 (v2) – signé.pdf';
  await attach(me.page, booking.id, file('pdf', long));
  await attach(me.page, booking.id, file('pdf', accented));
  expect((await bookingPage(me.page, booking.id)).attachments.map((a) => a.name)).toEqual([long, accented]);
});

test('F7 nom de fichier de 101 caractères : refusé', async ({ client, slots }) => {
  const { me, booking } = await scene(client, slots);
  await submitAttachment(me.page, booking.id, file('pdf', `${'n'.repeat(97)}.pdf`));
  await expectFormError(me.page);
  expect((await bookingPage(me.page, booking.id)).attachments).toEqual([]);
});

for (const who of ['staff', 'admin'] as const) {
  test(`F7 ${who} : voit et télécharge les pièces jointes, sans pouvoir en ajouter ni en supprimer`, async ({ client, staff, admin, slots }) => {
    const { me, booking } = await scene(client, slots);
    const upload = sized('jpeg', 3_000, 'photo.jpg');
    const id = await attach(me.page, booking.id, upload);
    const actor = who === 'staff' ? await staff() : await admin();
    const view = await bookingPage(actor.page, booking.id);
    expect(view.attachments).toEqual([{ id, name: 'photo.jpg', href: view.attachments[0].href, bytes: '3000', canDelete: false }]);
    expect(view.canUpload, 'pas de champ attachment-file').toBe(false);
    await expectDownload(actor, id, upload, 'jpeg');
  });
}

test('F7 réservation confirmée : le client ajoute et supprime encore', async ({ client, slots }) => {
  const { me, api, booking } = await scene(client, slots);
  await api.mustConfirm(booking.id);
  const id = await attach(me.page, booking.id, file('pdf'));
  expect((await scrapeBooking(me.page)).attachments[0].canDelete).toBe(true);
  await deleteAttachment(me.page, booking.id, id);
  expect((await bookingPage(me.page, booking.id)).attachments).toEqual([]);
});

test('F7 réservation annulée : ni ajout ni suppression, le téléchargement reste', async ({ client, slots }) => {
  const { me, api, booking } = await scene(client, slots);
  const upload = file('pdf', 'reste.pdf');
  const id = await attach(me.page, booking.id, upload);
  // Les formulaires sont relevés avant l'annulation, pour être rejoués après.
  await open(me.page, `/bookings/${booking.id}`);
  const addForm = await readForm(tid(me.page, 'attachment-submit'));
  const deleteForm = await readForm(tid(me.page, 'attachment-delete'));
  await api.mustCancel(booking.id);

  const view = await bookingPage(me.page, booking.id);
  expect(view.canUpload, 'plus de champ attachment-file').toBe(false);
  expect(view.attachments.map((a) => [a.id, a.canDelete]), 'plus de bouton attachment-delete').toEqual([[id, false]]);
  await replayForm(me.request, addForm, { files: { 'attachment-file': file('png', 'tard.png') } });
  await replayForm(me.request, deleteForm);
  expect((await bookingPage(me.page, booking.id)).attachments.map((a) => a.id), 'rien n\'est modifié').toEqual([id]);
  await expectDownload(me, id, upload, 'pdf');
});

test('F7 attachment_count suit les ajouts et les suppressions', async ({ client, slots }) => {
  const { me, api, booking } = await scene(client, slots);
  expect(booking.attachment_count).toBe(0);
  const one = await attach(me.page, booking.id, file('pdf'));
  await attach(me.page, booking.id, file('png'));
  expect((await api.mustGet(booking.id)).attachment_count).toBe(2);
  const listed = (await api.allBookings()).flat().find((b) => b.id === booking.id);
  expect(listed?.attachment_count, 'dans la liste aussi').toBe(2);
  await deleteAttachment(me.page, booking.id, one);
  expect((await api.mustGet(booking.id)).attachment_count).toBe(1);
});

test('F7 un visiteur anonyme qui demande une pièce jointe est redirigé vers /login', async ({ client, slots, visitor }) => {
  const { me, booking } = await scene(client, slots);
  const id = await attach(me.page, booking.id, file('pdf'));
  const { page } = await visitor();
  await page.goto(`/attachments/${id}`);
  expect(new URL(page.url()).pathname).toBe('/login');
});
