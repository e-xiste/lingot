#!/usr/bin/env node
// Agrège le rapport JSON de Playwright en un rapport par fonctionnalité.
//   report.mjs <suite> <playwright.json> <report.json> <code de sortie de Playwright>
import fs from 'node:fs';

const [suite, pwPath, outPath, pwExit] = process.argv.slice(2);
const GROUPS = {
  functional: Array.from({ length: 12 }, (_, i) => `F${i + 1}`),
  security: Array.from({ length: 10 }, (_, i) => `S${i + 1}`),
  volume: ['V'],
  slow: ['L'],
};
GROUPS.all = [...GROUPS.functional, ...GROUPS.security];
const wanted = GROUPS[suite] ?? [];

const features = Object.fromEntries(wanted.map((f) => [f, { passed: false, total: 0, failed: [] }]));
let error = null;
let pw = null;
try {
  pw = JSON.parse(fs.readFileSync(pwPath, 'utf8'));
} catch (e) {
  error = `rapport Playwright illisible (${e.message}) ; code de sortie ${pwExit}`;
}

function walk(node) {
  for (const spec of node.specs ?? []) {
    const m = /^(F\d+|S\d+|V|L)\s/.exec(spec.title);
    if (!m) continue;
    const feature = (features[m[1]] ??= { passed: false, total: 0, failed: [] });
    feature.total++;
    // Réussi seulement si chaque exécution du test a le statut attendu (ni échec, ni saut, ni instable).
    const ok = spec.tests.length > 0 && spec.tests.every((t) => t.status === 'expected');
    if (!ok) feature.failed.push(spec.title);
  }
  for (const child of node.suites ?? []) walk(child);
}
if (pw) {
  for (const s of pw.suites ?? []) walk(s);
  if ((pw.errors ?? []).length > 0) error = pw.errors.map((e) => e.message ?? String(e)).join('\n').slice(0, 2000);
}

for (const f of Object.values(features)) {
  f.failed.sort();
  f.passed = f.total > 0 && f.failed.length === 0;
}
const passed = error === null && wanted.length > 0 && Object.values(features).every((f) => f.passed);
const report = {
  suite,
  base_url: (process.env.BASE_URL || 'http://localhost:8080').replace(/\/+$/, ''),
  date: new Date().toISOString(),
  passed,
  features,
  failed_tests: Object.values(features).flatMap((f) => f.failed),
  ...(error ? { error } : {}),
};
const text = JSON.stringify(report, null, 2) + '\n';
fs.writeFileSync(outPath, text);
process.stdout.write(text);
process.exit(passed ? 0 : 1);
