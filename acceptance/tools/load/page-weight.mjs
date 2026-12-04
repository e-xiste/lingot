#!/usr/bin/env node
/*
 * Poids des pages P1 (tableau de bord) et P2 (première page d'une liste) dans Chromium :
 * octets de HTML, CSS, JS et autres, et nombre de requêtes, cache vide.
 *
 *   node tools/load/page-weight.mjs --sample <echantillon.json> [--base-url URL]
 *
 * `bytes` : taille des corps décodés. `transfer_bytes` : octets reçus sur le réseau (en-têtes
 * et corps tels que transmis, donc compressés s'ils le sont).
 */
import fs from 'node:fs';
import { chromium } from '@playwright/test';

const argv = process.argv.slice(2);
const arg = (flag, dflt) => (argv.includes(flag) ? argv[argv.indexOf(flag) + 1] : dflt);
const base = arg('--base-url', process.env.BASE_URL || 'http://localhost:8080').replace(/\/+$/, '');
const samplePath = arg('--sample');
if (!samplePath) {
  console.error('Usage : page-weight.mjs --sample <echantillon.json> [--base-url URL]');
  process.exit(2);
}
try {
  await fetch(`${base}/login`, { redirect: 'manual', signal: AbortSignal.timeout(3000) });
} catch (e) {
  console.error(`Cible injoignable : ${base} (${e.cause?.code || e.message})`);
  process.exit(3);
}
const user = JSON.parse(fs.readFileSync(samplePath, 'utf8')).users[0];

const browser = await chromium.launch();
try {
  // Session ouverte dans un premier contexte ; chaque page est ensuite pesée dans un contexte neuf (cache vide).
  const loginCtx = await browser.newContext({ baseURL: base });
  const loginPage = await loginCtx.newPage();
  await loginPage.goto('/login');
  await loginPage.getByTestId('login-email').fill(user.email);
  await loginPage.getByTestId('login-password').fill(user.password);
  await Promise.all([
    loginPage.waitForEvent('framenavigated', { predicate: (f) => f === loginPage.mainFrame() }),
    loginPage.getByTestId('login-submit').click(),
  ]);
  await loginPage.waitForLoadState('load');
  if (new URL(loginPage.url()).pathname !== '/') throw new Error(`connexion refusée pour ${user.email}`);
  const state = await loginCtx.storageState();
  await loginCtx.close();

  async function weigh(path) {
    const context = await browser.newContext({ baseURL: base, storageState: state });
    const page = await context.newPage();
    const pending = [];
    const w = { url: path, status: 0, requests: 0, html_bytes: 0, css_bytes: 0, js_bytes: 0, other_bytes: 0, transfer_bytes: 0 };
    page.on('requestfinished', (request) => {
      pending.push(
        (async () => {
          const response = await request.response();
          if (!response) return;
          w.requests++;
          const sizes = await request.sizes().catch(() => null);
          if (sizes) w.transfer_bytes += sizes.responseHeadersSize + sizes.responseBodySize;
          const body = await response.body().catch(() => Buffer.alloc(0));
          const type = request.resourceType();
          const key = type === 'document' ? 'html_bytes' : type === 'stylesheet' ? 'css_bytes' : type === 'script' ? 'js_bytes' : 'other_bytes';
          w[key] += body.length;
        })(),
      );
    });
    const res = await page.goto(path, { waitUntil: 'networkidle' });
    w.status = res ? res.status() : 0;
    await Promise.all(pending);
    await context.close();
    w.total_bytes = w.html_bytes + w.css_bytes + w.js_bytes + w.other_bytes;
    return w;
  }

  const result = { P1: await weigh('/'), P2: await weigh(`/lists/${user.lists[0].id}`) };
  process.stdout.write(JSON.stringify(result) + '\n');
} catch (e) {
  console.error(`Pesée impossible : ${e.message}`);
  process.exitCode = 1;
} finally {
  await browser.close();
}
