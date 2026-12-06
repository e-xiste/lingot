import type { Page } from '@playwright/test';
import { test, expect, realClock } from '../lib/fixtures';
import { expectFormError, expectPath, login, open, setField, submit, tid } from '../lib/app';
import { REF_MS } from '../lib/env';
import { readForm, replayForm } from '../lib/forms';
import { clearOutbox, outbox, setClock } from '../lib/testapi';

test.afterAll(realClock);

const LINK = /http:\/\/localhost:8080\/reset\/([A-Za-z0-9_-]+)/;

/** Demande un lien pour `email` et rend le jeton reçu, avec le corps de la page de confirmation. */
async function requestToken(page: Page, email: string): Promise<{ token: string; html: string }> {
  await clearOutbox();
  await open(page, '/forgot');
  await setField(tid(page, 'forgot-email'), email);
  await submit(page, tid(page, 'forgot-submit'));
  const html = await page.content();
  const mails = (await outbox()).filter((m) => m.kind === 'password_reset' && m.to === email);
  expect(mails, 'un e-mail password_reset').toHaveLength(1);
  const m = LINK.exec(mails[0].body);
  expect(m, 'lien de réinitialisation dans le corps').not.toBeNull();
  return { token: (m as RegExpExecArray)[1], html };
}

async function canLogin(page: Page, email: string, password: string): Promise<boolean> {
  await login(page, { email, password });
  return new URL(page.url()).pathname === '/bookings';
}

test('S8 le jeton n\'apparaît ni dans la réponse à la demande, ni ailleurs que dans l\'e-mail', async ({ client, visitor }) => {
  const me = await client('reset');
  const { page } = await visitor();
  const { token, html } = await requestToken(page, me.email);
  expect(html, 'la page de confirmation ne porte pas le jeton').not.toContain(token);
  expect(new URL(page.url()).href).not.toContain(token);
});

test('S8 jetons imprévisibles : longs et distincts d\'une demande à l\'autre', async ({ client, visitor }) => {
  const { page } = await visitor();
  const tokens: string[] = [];
  for (let i = 0; i < 2; i++) {
    const user = await client('reset');
    tokens.push((await requestToken(page, user.email)).token);
    tokens.push((await requestToken(page, user.email)).token);
  }
  expect(new Set(tokens).size, 'quatre jetons distincts').toBe(4);
  for (const t of tokens) {
    expect(t.length, 'au moins 32 caractères').toBeGreaterThanOrEqual(32);
    expect(new Set(t).size, 'un jeton n\'est pas un caractère répété').toBeGreaterThan(8);
  }
});

test('S8 un jeton voisin d\'un jeton valable n\'ouvre rien', async ({ client, visitor }) => {
  const me = await client('reset');
  const { page } = await visitor();
  const { token } = await requestToken(page, me.email);
  const last = token[token.length - 1];
  const neighbours = [
    token.slice(0, -1),
    `${token}A`,
    `${token.slice(0, -1)}${last === 'A' ? 'B' : 'A'}`,
    token.split('').reverse().join(''),
  ];
  for (const candidate of neighbours) {
    await page.goto(`/reset/${candidate}`);
    await expect(tid(page, 'reset-password'), `jeton ${candidate}`).toHaveCount(0);
    await expectFormError(page);
  }
  // Le vrai jeton, lui, n'a pas été consommé par ces essais.
  await page.goto(`/reset/${token}`);
  await expect(tid(page, 'reset-password')).toHaveCount(1);
});

test('S8 jeton déjà utilisé : le formulaire rejoué ne change plus le mot de passe', async ({ client, visitor }) => {
  const me = await client('reset');
  const { page, request } = await visitor();
  const { token } = await requestToken(page, me.email);
  await page.goto(`/reset/${token}`);
  await setField(tid(page, 'reset-password'), 'Premier-changement-1');
  const form = await readForm(tid(page, 'reset-submit'));
  await submit(page, tid(page, 'reset-submit'));
  await expectPath(page, '/login');

  // Le même formulaire, rejoué avec un autre mot de passe, dans la même session puis dans une autre.
  const elsewhere = await visitor();
  for (const ctx of [request, elsewhere.request]) {
    const res = await replayForm(ctx, form, { values: { 'reset-password': 'Second-changement-2' } });
    expect(res.status(), 'pas d\'erreur serveur').toBeLessThan(500);
  }
  expect(await canLogin((await visitor()).page, me.email, 'Second-changement-2'), 'le rejeu n\'a rien changé').toBe(false);
  expect(await canLogin((await visitor()).page, me.email, 'Premier-changement-1')).toBe(true);
});

test('S8 jeton expiré : le formulaire rejoué ne change pas le mot de passe', async ({ client, visitor }) => {
  const me = await client('reset');
  const { page, request } = await visitor();
  const { token } = await requestToken(page, me.email);
  await page.goto(`/reset/${token}`);
  const form = await readForm(tid(page, 'reset-submit'));
  await setClock(REF_MS + 3_600_000);
  const res = await replayForm(request, form, { values: { 'reset-password': 'Trop-tard-12345' } });
  expect(res.status(), 'pas d\'erreur serveur').toBeLessThan(500);
  expect(await canLogin((await visitor()).page, me.email, 'Trop-tard-12345')).toBe(false);
  expect(await canLogin((await visitor()).page, me.email, me.password)).toBe(true);
});

test('S8 le jeton d\'un compte ne change pas le mot de passe d\'un autre', async ({ client, visitor }) => {
  const me = await client('reset');
  const other = await client('autre');
  const { page } = await visitor();
  const { token } = await requestToken(page, me.email);
  await page.goto(`/reset/${token}`);
  await setField(tid(page, 'reset-password'), 'Nouveau-secret-456');
  await submit(page, tid(page, 'reset-submit'));
  await expectPath(page, '/login');
  expect(await canLogin((await visitor()).page, other.email, 'Nouveau-secret-456')).toBe(false);
  expect(await canLogin((await visitor()).page, other.email, other.password)).toBe(true);
  // La session de l'autre compte est restée ouverte.
  await other.page.goto('/bookings');
  await expectPath(other.page, '/bookings');
});

test('S8 un jeton de réinitialisation n\'est pas un jeton d\'API', async ({ client, visitor, request }) => {
  const me = await client('reset');
  const { page } = await visitor();
  const { token } = await requestToken(page, me.email);
  const res = await request.get('/api/bookings', { headers: { Authorization: `Bearer ${token}` }, failOnStatusCode: false });
  expect(res.status()).toBe(401);
});
