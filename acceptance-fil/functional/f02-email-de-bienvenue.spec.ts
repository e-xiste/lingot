import { test, expect } from '../lib/fixtures';
import { expectUser, fillSignup, hasSession, newAccount, open, signup, tid, trySignup, expectFormError } from '../lib/app';
import { readForm, replayForm } from '../lib/forms';
import { MAIL_KEY, sleep } from '../lib/env';
import type { MailMode } from '../lib/mail';

test("F2-01 L'inscription envoie un e-mail de bienvenue, forme exacte", async ({ visitor, mailbox }) => {
  const c = newAccount();
  await signup((await visitor()).page, c);
  const sent = await mailbox.arrival(c.email);
  expect(sent.method).toBe('POST');
  expect(sent.path).toBe('/mail');
  expect(sent.authorization).toBe(`Bearer ${MAIL_KEY}`);
  expect(sent.contentType ?? '').toMatch(/^application\/json\s*(;|$)/i);
  const body = { ...sent.body, to: String(sent.body?.to).toLowerCase() };
  expect(body).toEqual({ to: c.email.toLowerCase(), template: 'welcome', handle: c.handle });
});

test("F2-02 Un envoi accepté n'est pas refait", async ({ visitor, mailbox }) => {
  const c = newAccount();
  await signup((await visitor()).page, c);
  await mailbox.arrival(c.email);
  await mailbox.onlyOnce(c.email, 12_000);
});

test('F2-03 Une inscription refusée n\'envoie rien', async ({ visitor, mailbox }) => {
  const v = await visitor();
  const c = newAccount({ password: 'court' });
  await trySignup(v.page, c);
  await expectFormError(v.page);
  await sleep(5_000);
  expect(await mailbox.to(c.email)).toHaveLength(0);
});

const FAILURES: [string, MailMode, string][] = [
  ['F2-04', 'fail', 'répond 5xx'],
  ['F2-05', 'stopped', 'refuse la connexion'],
  ['F2-06', 'hang', 'ne répond pas'],
];
for (const [id, mode, label] of FAILURES) {
  test(`${id} L'inscription réussit en moins de 2 secondes quand le service ${label}`, async ({ visitor, mailbox }) => {
    await mailbox.mode(mode);
    // Plusieurs inscriptions de suite : la première panne ne doit pas retenir les suivantes.
    for (let i = 0; i < 4; i++) {
      const v = await visitor();
      const c = newAccount();
      await open(v.page, '/signup');
      await fillSignup(v.page, c);
      const form = await readForm(tid(v.page, 'signup-submit'));
      const t0 = performance.now();
      const res = await replayForm(v.request, form);
      const ms = performance.now() - t0;
      expect([301, 302, 303], `inscription ${i + 1} : redirection (statut ${res.status()})`).toContain(res.status());
      expect(ms, `inscription ${i + 1} : durée en ms`).toBeLessThan(2_000);
      expect(await hasSession(v.page)).toBe(true);
      await expectUser(v.page, c.handle);
    }
  });
}

test('F2-07 Un envoi refusé une fois par le service est repris', async ({ visitor, mailbox }) => {
  test.setTimeout(120_000);
  await mailbox.mode('fail');
  const c = newAccount();
  await signup((await visitor()).page, c);
  await expect.poll(async () => (await mailbox.to(c.email)).length, { message: 'une première tentative', timeout: 60_000 }).toBeGreaterThan(0);
  await mailbox.mode('ok');
  await mailbox.arrival(c.email);
});
