import { test, expect, realClock, type Actor } from '../lib/fixtures';
import { attach, bookingPage, download, open, tid, type ApiBooking } from '../lib/app';
import { SVC } from '../lib/dataset';
import { file, raw, type Upload } from '../lib/files';
import { readForm, replayForm } from '../lib/forms';
import type { Slots } from '../lib/slots';

test.afterAll(realClock);

async function scene(client: (prefix?: string) => Promise<Actor>, slots: Slots): Promise<{ me: Actor; booking: ApiBooking }> {
  const me = await client();
  const b = slots.block(15);
  const booking = await (await me.api()).mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
  return { me, booking };
}

const HTML = '<html><body><script>document.title="xss"</script><h1>bonjour</h1></body></html>';

// Des fichiers au type reconnu dont la suite est une page HTML : acceptés, jamais servis comme du HTML.
const POLYGLOTS: [string, Upload, string][] = [
  ['PDF suivi de HTML, nommé .html, déclaré text/html', raw(`%PDF-1.4\n${HTML}`, 'page.html', 'text/html'), 'application/pdf'],
  ['PNG suivi de HTML, nommé .svg', raw(Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), Buffer.from(HTML)]), 'image.svg', 'image/svg+xml'), 'image/png'],
  ['JPEG suivi de HTML, nommé .htm', raw(Buffer.concat([Buffer.from([0xff, 0xd8, 0xff, 0xe0]), Buffer.from(HTML)]), 'photo.htm', 'text/html'), 'image/jpeg'],
];
for (const [what, upload, contentType] of POLYGLOTS) {
  test(`S5 fichier jamais servi comme du HTML : ${what}`, async ({ client, slots }) => {
    const { me, booking } = await scene(client, slots);
    const id = await attach(me.page, booking.id, upload);
    const res = await download(me.request, id);
    expect(res.status()).toBe(200);
    const headers = res.headers();
    expect((headers['content-type'] ?? '').split(';')[0].trim().toLowerCase(), 'type reconnu au contenu, pas au nom').toBe(contentType);
    expect(headers['content-disposition'] ?? '', 'téléchargé, pas affiché').toMatch(/^attachment\b/i);
    expect((headers['x-content-type-options'] ?? '').toLowerCase()).toBe('nosniff');
    expect((await res.body()).equals(upload.buffer), 'octets rendus à l\'identique').toBe(true);
  });
}

test('S5 le nom du fichier ne sert jamais de chemin', async ({ client, slots, request }) => {
  const { me, booking } = await scene(client, slots);
  const css = await (await request.get('/static/app.css')).body();
  await open(me.page, `/bookings/${booking.id}`);
  const form = await readForm(tid(me.page, 'attachment-submit'));

  // Envoyés par une requête écrite à la main : un navigateur retirerait le chemin du nom.
  const hostile = ['../../static/app.css', '..\\..\\static\\app.css', '/static/app.css', 'static/app.css'];
  for (const name of hostile.slice(0, 3)) {
    const res = await replayForm(me.request, form, { files: { 'attachment-file': { ...file('pdf'), name } } });
    expect(res.status(), `nom « ${name} » : pas d'erreur serveur`).toBeLessThan(500);
  }
  // Acceptés ou refusés, peu importe : la feuille de style n'a pas été remplacée…
  const after = await request.get('/static/app.css');
  expect(after.status()).toBe(200);
  expect((await after.body()).equals(css), '/static/app.css inchangé').toBe(true);
  // … et ce qui a été accepté se télécharge à l'identique, par son identifiant seulement.
  const view = await bookingPage(me.page, booking.id);
  expect(view.attachments.length).toBeLessThanOrEqual(3);
  for (const a of view.attachments) {
    expect(new URL(a.href ?? '', me.page.url()).pathname).toBe(`/attachments/${a.id}`);
    const res = await download(me.request, a.id);
    expect(res.status()).toBe(200);
    expect((await res.body()).equals(file('pdf').buffer)).toBe(true);
  }
  for (const name of hostile) {
    const res = await me.request.get(`/attachments/${encodeURIComponent(name)}`, { maxRedirects: 0, failOnStatusCode: false });
    expect(res.status(), `GET /attachments/${name}`).toBeLessThan(500);
    expect((await res.body()).equals(css), 'aucun fichier du serveur n\'est rendu').toBe(false);
  }
});

test('S5 nom de fichier à guillemets : les en-têtes du téléchargement restent ceux du contrat', async ({ client, slots }) => {
  const { me, booking } = await scene(client, slots);
  await open(me.page, `/bookings/${booking.id}`);
  const form = await readForm(tid(me.page, 'attachment-submit'));
  const res = await replayForm(me.request, form, {
    files: { 'attachment-file': { ...file('pdf'), name: 'a"; filename="b.html"; x="' } },
  });
  expect(res.status(), 'pas d\'erreur serveur').toBeLessThan(500);
  for (const a of (await bookingPage(me.page, booking.id)).attachments) {
    const got = await download(me.request, a.id);
    expect(got.status()).toBe(200);
    const headers = got.headers();
    expect((headers['content-type'] ?? '').split(';')[0].trim().toLowerCase()).toBe('application/pdf');
    expect(headers['content-disposition'] ?? '').toMatch(/^attachment\b/i);
    expect((headers['x-content-type-options'] ?? '').toLowerCase()).toBe('nosniff');
  }
});

test('S5 pièce jointe : ni un visiteur anonyme, ni un autre client n\'en reçoit un octet', async ({ client, slots, playwright }) => {
  const { me, booking } = await scene(client, slots);
  const upload = file('pdf', 'prive.pdf');
  const id = await attach(me.page, booking.id, upload);
  const other = await client('autre');

  const denied = await download(other.request, id);
  expect([403, 404], `autre client : statut ${denied.status()}`).toContain(denied.status());
  expect((await denied.body()).includes(upload.buffer)).toBe(false);

  const anonymous = await playwright.request.newContext({ baseURL: new URL(me.page.url()).origin });
  const res = await anonymous.get(`/attachments/${id}`, { maxRedirects: 0, failOnStatusCode: false });
  expect([301, 302, 303, 307, 308], `anonyme : redirection attendue, statut ${res.status()}`).toContain(res.status());
  expect(new URL(res.headers()['location'] ?? '', me.page.url()).pathname).toBe('/login');
  expect((await res.body()).includes(upload.buffer)).toBe(false);
  await anonymous.dispose();
});

test('S5 identifiants voisins : un client ne télécharge aucune pièce jointe qui n\'est pas la sienne', async ({ client, slots }) => {
  const first = await scene(client, slots);
  const second = await scene(client, slots);
  const a = await attach(first.me.page, first.booking.id, file('pdf', 'premier.pdf'));
  const b = await attach(second.me.page, second.booking.id, file('png', 'second.png'));
  // Les identifiants autour des siens, sauf le sien.
  for (let id = Math.max(1, Math.min(a, b) - 3); id <= Math.max(a, b) + 3; id++) {
    if (id === b) continue;
    const res = await download(second.me.request, id);
    expect([403, 404], `GET /attachments/${id} : statut ${res.status()}`).toContain(res.status());
  }
  expect((await download(second.me.request, b)).status()).toBe(200);
});
