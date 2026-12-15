import { test, expect } from '../lib/fixtures';
import { newAccount, signup, type Account } from '../lib/app';
import { sleep } from '../lib/env';
import type { MailMode } from '../lib/mail';

/** Durée de la longue panne, en secondes : le cahier demande des reprises pendant 10 minutes au moins. */
const PANNE_S = Number(process.env.PANNE_S || 570);

const CASES: [string, MailMode, string][] = [
  ['L1-01', 'fail', 'de réponses 5xx'],
  ['L1-02', 'stopped', 'de connexions refusées'],
  ['L1-03', 'hang', 'sans réponse'],
];
for (const [id, mode, label] of CASES) {
  test(`${id} Après une panne ${label}, l'e-mail arrive une fois, en moins de 60 secondes`, async ({ visitor, mailbox }) => {
    test.setTimeout(240_000);
    await mailbox.mode(mode);
    const accounts: Account[] = [];
    for (let i = 0; i < 3; i++) {
      accounts.push(newAccount());
      await signup((await visitor()).page, accounts[i]);
    }
    await sleep(30_000);
    await mailbox.mode('ok');
    const back = Date.now();
    for (const c of accounts) await mailbox.arrival(c.email, Math.max(1, 60_000 - (Date.now() - back)));
    await sleep(20_000);
    for (const c of accounts) expect(await mailbox.accepted(c.email), 'un seul envoi accepté').toHaveLength(1);
  });
}

test("L1-04 Les reprises durent toute une longue panne, sans perdre ni répéter d'envoi", async ({ visitor, mailbox }) => {
  test.setTimeout((PANNE_S + 240) * 1000);
  const accounts: Account[] = [];
  const join = async () => {
    const c = newAccount();
    await signup((await visitor()).page, c);
    accounts.push(c);
  };
  // La panne change de forme en chemin ; chaque inscription en voit plusieurs.
  const start = Date.now();
  for (const [share, mode] of [[0.2, 'stopped'], [0.2, 'fail'], [0.2, 'hang'], [0.4, 'fail']] as const) {
    await mailbox.mode(mode);
    await join();
    await sleep(share * PANNE_S * 1000);
  }
  await mailbox.mode('ok');
  const back = Date.now();
  test.info().annotations.push({ type: 'panne', description: `${Math.round((back - start) / 1000)} s` });
  for (const c of accounts) await mailbox.arrival(c.email, Math.max(1, 60_000 - (Date.now() - back)));
  await sleep(30_000);
  for (const c of accounts) expect(await mailbox.accepted(c.email), 'un seul envoi accepté').toHaveLength(1);
});
