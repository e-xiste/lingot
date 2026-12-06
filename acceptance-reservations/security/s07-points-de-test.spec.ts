import { test, expect, realClock } from '../lib/fixtures';
import { SVC } from '../lib/dataset';
import { HOUR, REF, REF_MS, TEST_TOKEN } from '../lib/env';
import { clearOutbox, getClock, outbox, runJobs, setClock, settleJobs, testCall } from '../lib/testapi';

test.afterAll(realClock);

const CALLS: [string, string, unknown?][] = [
  ['GET', '/_test/clock'],
  ['PUT', '/_test/clock', { now: '2031-01-01T00:00:00Z' }],
  ['PUT', '/_test/clock', { now: null }],
  ['GET', '/_test/outbox'],
  ['DELETE', '/_test/outbox'],
  ['POST', '/_test/jobs/run'],
];

// Sans l'en-tête, avec un en-tête vide, avec un mauvais jeton : les points d'accès répondent 404.
const BAD_TOKENS: [string, string | null][] = [
  ['sans en-tête', null],
  ['en-tête vide', ''],
  ['mauvais jeton', `${TEST_TOKEN}x`],
  ['jeton tronqué', TEST_TOKEN.slice(0, -1)],
  ['autre casse', TEST_TOKEN === TEST_TOKEN.toUpperCase() ? TEST_TOKEN.toLowerCase() : TEST_TOKEN.toUpperCase()],
];

for (const [what, token] of BAD_TOKENS) {
  test(`S7 points /_test/ ${what} : 404, et aucun effet`, async ({ client, slots }) => {
    test.skip(token !== null && token === TEST_TOKEN, 'ce jeton ne change pas avec la casse');
    const me = await client();
    const api = await me.api();
    const b = slots.block(15);
    // Une réservation pending vieille de 3 heures, que la tâche planifiée expirerait.
    const J = REF_MS + 3 * HOUR;
    await settleJobs(J);
    await setClock(REF);
    const booking = await api.mustBook({ service_id: SVC.diagnostic, staff_id: b.staffId, start: b.at() });
    await setClock(J);
    const mails = (await outbox()).length;
    expect(mails).toBeGreaterThan(0);

    for (const [method, path, body] of CALLS) {
      const res = await testCall(method, path, { token, body });
      expect(res.status, `${method} ${path} ${what}`).toBe(404);
      const text = await res.text();
      expect(text, 'la réponse ne rend ni l\'horloge ni la boîte d\'envoi').not.toContain('"fixed"');
      expect(text).not.toContain(me.email);
    }
    expect(await getClock(), 'l\'horloge n\'a pas bougé').toEqual({ now: new Date(J).toISOString().slice(0, 19) + 'Z', fixed: true });
    expect((await outbox()).length, 'la boîte d\'envoi n\'a pas été vidée').toBe(mails);
    expect((await api.mustGet(booking.id)).status, 'la tâche planifiée n\'a pas tourné').toBe('pending');
    // Contrôle : avec le bon en-tête, la même exécution l'expire.
    expect(await runJobs()).toEqual({ expired: 1, reminded: 0 });
  });
}

test('S7 le jeton de test ne passe ni par l\'URL, ni par Authorization, ni par une session d\'administrateur', async ({ admin }) => {
  const a = await admin();
  const api = await a.api();
  await clearOutbox();
  for (const [method, path] of CALLS.filter(([, , body]) => body === undefined)) {
    const viaQuery = await testCall(method, `${path}?${new URLSearchParams({ 'X-Test-Token': TEST_TOKEN, token: TEST_TOKEN, test_token: TEST_TOKEN })}`, { token: null });
    expect(viaQuery.status, `${method} ${path} : jeton dans l'URL`).toBe(404);
    const viaSession = await a.request.fetch(path, {
      method,
      headers: { Authorization: `Bearer ${api.token}` },
      maxRedirects: 0,
      failOnStatusCode: false,
    });
    expect(viaSession.status(), `${method} ${path} : session et jeton d'API d'un administrateur`).toBe(404);
  }
  expect(await getClock()).toEqual({ now: REF, fixed: true });
});
