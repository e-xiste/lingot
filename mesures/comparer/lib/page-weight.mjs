#!/usr/bin/env node
/*
 * Poids des pages dans Chromium, cache vide : octets bruts (corps décodés) et octets reçus
 * (corps tels que transmis, compressés s'ils le sont) par type, en-têtes à part, nombre de requêtes.
 * Copie adaptée de acceptance/tools/load/page-weight.mjs : la liste des pages vient de la
 * description de la démo, et les sessions sont celles ouvertes par sessions.mjs.
 *
 *   node lib/page-weight.mjs --sessions <sessions.json> --pages <pages.json> --base-url URL
 */
import fs from 'node:fs';
import { chromium } from './navigateur.mjs';

const argv = process.argv.slice(2);
const arg = (flag) => (argv.includes(flag) ? argv[argv.indexOf(flag) + 1] : null);
const base = (arg('--base-url') || '').replace(/\/+$/, '');
if (!arg('--sessions') || !arg('--pages') || !base) {
  console.error('Usage : page-weight.mjs --sessions <sessions.json> --pages <pages.json> --base-url URL');
  process.exit(2);
}
const sessions = JSON.parse(fs.readFileSync(arg('--sessions'), 'utf8')).sessions;
const pages = JSON.parse(fs.readFileSync(arg('--pages'), 'utf8'));
const host = new URL(base).hostname;

const browser = await chromium().launch();
try {
  async function weigh(p) {
    const context = await browser.newContext({ baseURL: base });
    if (p.role) {
      const s = sessions.find((x) => x.role === p.role);
      if (!s) throw new Error(`aucune session ${p.role}`);
      await context.addCookies(Object.entries(s.cookies).map(([name, value]) => ({ name, value, domain: host, path: '/' })));
    }
    const page = await context.newPage();
    const pending = [];
    const w = {
      url: p.url, role: p.role, status: 0, requests: 0,
      html_bytes: 0, css_bytes: 0, js_bytes: 0, other_bytes: 0,
      html_wire_bytes: 0, css_wire_bytes: 0, js_wire_bytes: 0, other_wire_bytes: 0,
      headers_bytes: 0, encodings: [],
    };
    page.on('requestfinished', (request) => {
      pending.push(
        (async () => {
          const response = await request.response();
          if (!response) return;
          w.requests++;
          const type = request.resourceType();
          const key = type === 'document' ? 'html' : type === 'stylesheet' ? 'css' : type === 'script' ? 'js' : 'other';
          const sizes = await request.sizes().catch(() => null);
          if (sizes) {
            w[`${key}_wire_bytes`] += sizes.responseBodySize;
            w.headers_bytes += sizes.responseHeadersSize;
          }
          const body = await response.body().catch(() => Buffer.alloc(0));
          w[`${key}_bytes`] += body.length;
          const enc = response.headers()['content-encoding'];
          if (enc && !w.encodings.includes(enc)) w.encodings.push(enc);
        })(),
      );
    });
    const res = await page.goto(p.url, { waitUntil: 'networkidle' });
    w.status = res ? res.status() : 0;
    await Promise.all(pending);
    await context.close();
    w.total_bytes = w.html_bytes + w.css_bytes + w.js_bytes + w.other_bytes;
    w.total_wire_bytes = w.html_wire_bytes + w.css_wire_bytes + w.js_wire_bytes + w.other_wire_bytes;
    return w;
  }
  const result = {};
  for (const p of pages) result[p.id] = await weigh(p);
  process.stdout.write(JSON.stringify(result) + '\n');
} catch (e) {
  console.error(`Pesée impossible : ${e.message}`);
  process.exitCode = 1;
} finally {
  await browser.close();
}
