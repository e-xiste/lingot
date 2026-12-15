import { test, expect } from '../lib/fixtures';
import { expectClosed, expectFormError, login, newAccount, signup, tryLogin, visit } from '../lib/app';
import { expectError } from '../lib/api';
import { LIVRAISON, sleep } from '../lib/env';
import { arreter, demarrer, importer } from '../lib/livraison';

test.skip(!LIVRAISON, "LIVRAISON absente : donner le dossier de la livraison pour les tests d'import");

test("L3-01 L'import vide les comptes, les jetons, les sessions et les envois en attente, et n'envoie aucun e-mail", async ({ account, visitor, mailbox, data }) => {
  test.setTimeout(600_000);
  await mailbox.mode('fail');
  const a = await account();
  const pending = newAccount();
  await signup((await visitor()).page, pending);
  await arreter();
  await mailbox.mode('ok');
  const before = Date.now();
  await importer();
  await demarrer();
  expect(await visit((await visitor()).page, `/u/${a.handle}`), 'le compte créé avant a disparu').toBe(404);
  expectError(await a.api.call('GET', '/api/me'), 401, 'unauthorized', 'ancien jeton');
  await expectClosed(a.page, '/');
  const v = await visitor();
  await tryLogin(v.page, a);
  await expectFormError(v.page);
  await login(v.page, data.user('ana'));
  await sleep(Math.max(0, 65_000 - (Date.now() - before)));
  const sent = (await mailbox.log()).filter((m) => m.at > before);
  expect(sent.map((m) => m.body?.to), 'aucun envoi après l\'import').toEqual([]);
});

test("L3-02 Deux imports de suite donnent le même résultat", async ({ visitor, data }) => {
  test.setTimeout(600_000);
  await arreter();
  await importer();
  await importer();
  await demarrer();
  const v = await visitor();
  await login(v.page, data.user('casse'));
  expect(await visit(v.page, '/p/600')).toBe(200);
  expect(await visit(v.page, '/p/601')).toBe(404);
});
