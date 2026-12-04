#!/usr/bin/env node
/*
 * Prépare les sessions et les jetons avant la mesure.
 *
 *   node tools/load/sessions.mjs --sample <echantillon.json> --out <sessions.json> [--count 64] [--base-url URL]
 *
 * Pour chaque utilisateur de l'échantillon : connexion par le formulaire réel de /login
 * (repéré par ses data-testid, dans un vrai navigateur), puis bouton create-token de
 * /settings. Les cookies et le jeton sont écrits pour les scénarios k6.
 */
import fs from 'node:fs';
import { chromium } from '@playwright/test';

const opt = { sample: null, out: null, count: 64, baseUrl: process.env.BASE_URL || 'http://localhost:8080' };
const argv = process.argv.slice(2);
for (let i = 0; i < argv.length; i++) {
  if (argv[i] === '--sample') opt.sample = argv[++i];
  else if (argv[i] === '--out') opt.out = argv[++i];
  else if (argv[i] === '--count') opt.count = Number(argv[++i]);
  else if (argv[i] === '--base-url') opt.baseUrl = argv[++i];
}
if (!opt.sample || !opt.out) {
  console.error('Usage : sessions.mjs --sample <echantillon.json> --out <sessions.json> [--count 64] [--base-url URL]');
  process.exit(2);
}
const base = opt.baseUrl.replace(/\/+$/, '');

try {
  await fetch(`${base}/login`, { redirect: 'manual', signal: AbortSignal.timeout(3000) });
} catch (e) {
  console.error(`Cible injoignable : ${base} (${e.cause?.code || e.message})`);
  process.exit(3);
}

const users = JSON.parse(fs.readFileSync(opt.sample, 'utf8')).users.slice(0, opt.count);
const browser = await chromium.launch();
const sessions = new Array(users.length);

async function clickNav(page, testid) {
  await Promise.all([
    page.waitForEvent('framenavigated', { predicate: (f) => f === page.mainFrame() }),
    page.getByTestId(testid).click(),
  ]);
  await page.waitForLoadState('load');
}

async function prepare(i) {
  const u = users[i];
  const context = await browser.newContext({ baseURL: base, javaScriptEnabled: false });
  context.setDefaultTimeout(15000);
  try {
    const page = await context.newPage();
    await page.goto('/login');
    await page.getByTestId('login-email').fill(u.email);
    await page.getByTestId('login-password').fill(u.password);
    await clickNav(page, 'login-submit');
    if (new URL(page.url()).pathname !== '/') throw new Error(`connexion refusée pour ${u.email} (page ${page.url()})`);
    await page.goto('/settings');
    await clickNav(page, 'create-token');
    const el = page.getByTestId('token-value');
    const token = ((await el.evaluate((e) => e.value || e.textContent || '')) ?? '').trim();
    if (!token) throw new Error(`jeton vide pour ${u.email}`);
    const cookies = Object.fromEntries((await context.cookies()).map((c) => [c.name, c.value]));
    sessions[i] = { id: u.id, email: u.email, cookies, token, lists: u.lists };
  } finally {
    await context.close();
  }
}

let next = 0;
let failure = null;
async function worker() {
  while (next < users.length && !failure) {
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
fs.writeFileSync(opt.out, JSON.stringify({ base_url: base, sessions }) + '\n');
console.log(`${opt.out} : ${sessions.length} sessions`);
