#!/usr/bin/env node
/*
 * Ouvre les sessions et crée les jetons avant la mesure, par les formulaires réels.
 * Copie adaptée de acceptance/tools/load/sessions.mjs : les comptes, les data-testid du
 * formulaire de connexion et ceux de la page du jeton viennent de la description de la démo.
 *
 *   node lib/sessions.mjs --plan <plan.json> --out <sessions.json> --base-url URL
 *
 * plan.json : { comptes: [{ email, password, role, … }], connexion, jeton, params }.
 * Sortie : { base_url, params, sessions: [{ …compte sans mot de passe, cookies, token }] }.
 */
import fs from 'node:fs';
import { chromium } from './navigateur.mjs';

const argv = process.argv.slice(2);
const arg = (flag) => (argv.includes(flag) ? argv[argv.indexOf(flag) + 1] : null);
const planPath = arg('--plan');
const out = arg('--out');
const base = (arg('--base-url') || '').replace(/\/+$/, '');
if (!planPath || !out || !base) {
  console.error('Usage : sessions.mjs --plan <plan.json> --out <sessions.json> --base-url URL');
  process.exit(2);
}
const plan = JSON.parse(fs.readFileSync(planPath, 'utf8'));
const { connexion, jeton } = plan;

const browser = await chromium().launch();
const sessions = new Array(plan.comptes.length);

async function clickNav(page, testid) {
  await Promise.all([
    page.waitForEvent('framenavigated', { predicate: (f) => f === page.mainFrame() }),
    page.getByTestId(testid).click(),
  ]);
  await page.waitForLoadState('load');
}

async function prepare(i) {
  const { password, ...u } = plan.comptes[i];
  const context = await browser.newContext({ baseURL: base, javaScriptEnabled: false });
  context.setDefaultTimeout(20000);
  try {
    const page = await context.newPage();
    await page.goto(connexion.page);
    await page.getByTestId(connexion.email).fill(u.email);
    await page.getByTestId(connexion.motDePasse).fill(password);
    await clickNav(page, connexion.envoyer);
    if (new URL(page.url()).pathname === connexion.page) throw new Error(`connexion refusée pour ${u.email}`);
    let token = null;
    if (jeton) {
      await page.goto(jeton.page);
      await clickNav(page, jeton.bouton);
      const el = page.getByTestId(jeton.valeur);
      token = ((await el.evaluate((e) => e.value || e.textContent || '')) ?? '').trim();
      if (!token) throw new Error(`jeton vide pour ${u.email}`);
    }
    const cookies = Object.fromEntries((await context.cookies()).map((c) => [c.name, c.value]));
    sessions[i] = { ...u, cookies, token };
  } finally {
    await context.close();
  }
}

let next = 0;
let failure = null;
async function worker() {
  while (next < plan.comptes.length && !failure) {
    const i = next++;
    try {
      await prepare(i);
    } catch (e) {
      failure = e;
    }
  }
}
await Promise.all(Array.from({ length: 4 }, worker));
await browser.close();
if (failure) {
  console.error(`Préparation des sessions impossible : ${failure.message}`);
  process.exit(1);
}
fs.writeFileSync(out, JSON.stringify({ base_url: base, params: plan.params, sessions }) + '\n');
console.error(`${sessions.length} sessions ouvertes par le formulaire de ${connexion.page}`);
