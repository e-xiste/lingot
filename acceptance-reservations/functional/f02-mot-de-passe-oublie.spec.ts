import type { Page } from '@playwright/test';
import { test, expect, realClock } from '../lib/fixtures';
import { expectAnonymous, expectFormError, expectPath, login, open, setField, submit, tid } from '../lib/app';
import { REF, REF_MS, uniqueEmail } from '../lib/env';
import { clearOutbox, outbox, setClock, type Mail } from '../lib/testapi';

test.afterAll(realClock);

const LINK = /http:\/\/localhost:8080\/reset\/([A-Za-z0-9_-]+)/g;
const NEW_PASSWORD = 'Nouveau-secret-456';

/** Envoie la demande de `/forgot` ; l'élément forgot-done doit suivre. */
async function requestReset(page: Page, email: string): Promise<void> {
  await open(page, '/forgot');
  await setField(tid(page, 'forgot-email'), email);
  await submit(page, tid(page, 'forgot-submit'));
  await expect(tid(page, 'forgot-done'), 'élément forgot-done après la demande').toHaveCount(1);
}

function resetMails(mails: Mail[], email: string): Mail[] {
  return mails.filter((m) => m.kind === 'password_reset' && m.to === email);
}

/** Jeton du dernier e-mail password_reset envoyé à `email`. */
async function lastToken(email: string): Promise<string> {
  const mails = resetMails(await outbox(), email);
  expect(mails.length, `e-mail password_reset pour ${email}`).toBeGreaterThan(0);
  const tokens = Array.from(mails[mails.length - 1].body.matchAll(LINK)).map((m) => m[1]);
  expect(tokens, 'le lien figure une seule fois dans le corps').toHaveLength(1);
  return tokens[0];
}

/** Ouvre le lien et dit si le formulaire de changement est proposé. */
async function linkIsValid(page: Page, token: string): Promise<boolean> {
  await page.goto(`/reset/${token}`);
  const fields = await tid(page, 'reset-password').count();
  if (fields === 0) await expectFormError(page);
  else await expect(tid(page, 'reset-submit'), 'bouton reset-submit avec le champ').toHaveCount(1);
  return fields > 0;
}

async function submitNewPassword(page: Page, password: string): Promise<void> {
  await setField(tid(page, 'reset-password'), password);
  await submit(page, tid(page, 'reset-submit'));
}

test('F2 demande pour une adresse connue : forgot-done et un e-mail password_reset', async ({ client, visitor }) => {
  const me = await client('oubli');
  await clearOutbox();
  const { page } = await visitor();
  await requestReset(page, me.email);

  const mails = await outbox();
  expect(mails, 'un seul e-mail').toHaveLength(1);
  const mail = mails[0];
  expect(Object.keys(mail).sort()).toEqual(['body', 'booking_id', 'id', 'kind', 'sent_at', 'subject', 'to']);
  expect(mail).toMatchObject({ kind: 'password_reset', to: me.email, booking_id: null, sent_at: REF });
  expect(mail.subject, 'sujet non vide').toMatch(/\S/);
  const tokens = Array.from(mail.body.matchAll(LINK)).map((m) => m[1]);
  expect(tokens, 'le lien figure une seule fois dans le corps').toHaveLength(1);
  expect(tokens[0].length, 'jeton d\'au moins 32 caractères').toBeGreaterThanOrEqual(32);
  // Le jeton s'arrête là où les caractères admis s'arrêtent : rien d'autre ne le prolonge.
  expect(mail.body.split('http://localhost:8080/reset/').length - 1, 'une seule occurrence du lien').toBe(1);
});

test('F2 adresse inconnue : même réponse, aucun e-mail', async ({ client, visitor }) => {
  const me = await client('oubli');
  await clearOutbox();
  const unknown = uniqueEmail('personne');

  const seen: { path: string; text: string }[] = [];
  for (const email of [me.email, unknown]) {
    const { page } = await visitor();
    await requestReset(page, email);
    const text = await page.evaluate(() => (document.body.textContent ?? '').replace(/\s+/g, ' ').trim());
    seen.push({ path: new URL(page.url()).pathname, text: text.split(email).join('<adresse>') });
  }
  expect(seen[1], 'la réponse ne dit pas si l\'adresse est connue').toEqual(seen[0]);
  const mails = await outbox();
  expect(mails.map((m) => m.to), 'un e-mail pour l\'adresse connue, aucun pour l\'inconnue').toEqual([me.email]);
});

test('F2 lien valable : nouveau mot de passe, redirection vers /login, l\'ancien ne fonctionne plus', async ({ client, visitor }) => {
  const me = await client('oubli');
  const { page } = await visitor();
  await requestReset(page, me.email);
  const token = await lastToken(me.email);

  expect(await linkIsValid(page, token), 'lien valable').toBe(true);
  await submitNewPassword(page, NEW_PASSWORD);
  await expectPath(page, '/login');

  const old = await visitor();
  await login(old.page, me);
  await expectFormError(old.page);
  await expectAnonymous(old.page);
  const fresh = await visitor();
  await login(fresh.page, { email: me.email, password: NEW_PASSWORD });
  await expectPath(fresh.page, '/bookings');
});

test('F2 le lien ne sert qu\'une fois', async ({ client, visitor }) => {
  const me = await client('oubli');
  const { page } = await visitor();
  await requestReset(page, me.email);
  const token = await lastToken(me.email);
  expect(await linkIsValid(page, token)).toBe(true);
  await submitNewPassword(page, NEW_PASSWORD);
  await expectPath(page, '/login');

  const again = await visitor();
  expect(await linkIsValid(again.page, token), 'lien déjà utilisé : form-error, pas de champ').toBe(false);
});

test('F2 le lien vaut tant que moins de 60 minutes se sont écoulées', async ({ client, visitor }) => {
  const me = await client('oubli');
  const { page } = await visitor();
  await requestReset(page, me.email);
  const token = await lastToken(me.email);

  await setClock(REF_MS + 3_599_000);
  expect(await linkIsValid(page, token), 'à 59 min 59 s : valable').toBe(true);
  await setClock(REF_MS + 3_600_000);
  expect(await linkIsValid(page, token), 'à 60 min pile : expiré').toBe(false);
  await setClock(REF_MS + 2 * 3_600_000);
  expect(await linkIsValid(page, token), 'à 2 h : expiré').toBe(false);
});

test('F2 formulaire ouvert à temps mais envoyé à 60 minutes pile : refusé, mot de passe inchangé', async ({ client, visitor }) => {
  const me = await client('oubli');
  const { page } = await visitor();
  await requestReset(page, me.email);
  const token = await lastToken(me.email);

  await setClock(REF_MS + 3_599_000);
  expect(await linkIsValid(page, token)).toBe(true);
  await setClock(REF_MS + 3_600_000);
  await submitNewPassword(page, NEW_PASSWORD);
  await expectFormError(page);

  const fresh = await visitor();
  await login(fresh.page, { email: me.email, password: NEW_PASSWORD });
  await expectFormError(fresh.page);
  const old = await visitor();
  await login(old.page, me);
  await expectPath(old.page, '/bookings');
});

test('F2 une nouvelle demande invalide le lien précédent', async ({ client, visitor }) => {
  const me = await client('oubli');
  const { page } = await visitor();
  await requestReset(page, me.email);
  const first = await lastToken(me.email);
  await requestReset(page, me.email);
  const second = await lastToken(me.email);
  expect(second, 'deux jetons différents').not.toBe(first);

  expect(await linkIsValid(page, first), 'premier lien invalidé').toBe(false);
  expect(await linkIsValid(page, second), 'second lien valable').toBe(true);
});

test('F2 la demande d\'un autre compte n\'invalide pas le lien', async ({ client, visitor }) => {
  const me = await client('oubli');
  const other = await client('autre');
  const { page } = await visitor();
  await requestReset(page, me.email);
  const mine = await lastToken(me.email);
  await requestReset(page, other.email);
  expect(await linkIsValid(page, mine), 'lien toujours valable').toBe(true);
});

test('F2 après le changement, toutes les sessions ouvertes du compte sont fermées', async ({ client, visitor }) => {
  const me = await client('oubli');
  const second = await visitor();
  await login(second.page, me);
  await expectPath(second.page, '/bookings');

  const { page } = await visitor();
  await requestReset(page, me.email);
  const token = await lastToken(me.email);
  expect(await linkIsValid(page, token)).toBe(true);
  await submitNewPassword(page, NEW_PASSWORD);
  await expectPath(page, '/login');

  for (const session of [me.page, second.page]) {
    await session.goto('/bookings');
    await expectPath(session, '/login');
  }
});

test('F2 lien inconnu : form-error, pas de champ', async ({ visitor }) => {
  const { page } = await visitor();
  expect(await linkIsValid(page, 'Aa0_-'.repeat(8)), 'jeton jamais émis').toBe(false);
});

test('F2 nouveau mot de passe de 7 caractères : form-error, l\'ancien fonctionne toujours', async ({ client, visitor }) => {
  const me = await client('oubli');
  const { page } = await visitor();
  await requestReset(page, me.email);
  const token = await lastToken(me.email);
  expect(await linkIsValid(page, token)).toBe(true);
  await submitNewPassword(page, 'Court-7');
  await expectFormError(page);

  const old = await visitor();
  await login(old.page, me);
  await expectPath(old.page, '/bookings');
  const short = await visitor();
  await login(short.page, { email: me.email, password: 'Court-7' });
  await expectFormError(short.page);
});
