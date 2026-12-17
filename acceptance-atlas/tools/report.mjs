#!/usr/bin/env node
// Agrège le rapport JSON de Playwright en un rapport par exigence (préfixe du nom de test : F1, K3, A2, ...).
//   report.mjs <groupe> <playwright.json> <report.json> <code de sortie de Playwright>
import fs from 'node:fs';

const [suite, pwPath, outPath, pwExit] = process.argv.slice(2);
const features = {};
let error = null;
let pw = null;
try {
  pw = JSON.parse(fs.readFileSync(pwPath, 'utf8'));
} catch (e) {
  error = `rapport Playwright illisible (${e.message}) ; code de sortie ${pwExit}`;
}

function walk(node) {
  for (const spec of node.specs ?? []) {
    const m = /^([A-Z]\d+)-\d+\s/.exec(spec.title);
    if (!m) continue;
    const feature = (features[m[1]] ??= { passed: false, total: 0, failed: [], skipped: [] });
    feature.total++;
    const status = spec.tests.map((t) => t.status);
    if (status.length > 0 && status.every((s) => s === 'skipped')) feature.skipped.push(spec.title);
    else if (status.length === 0 || !status.every((s) => s === 'expected')) feature.failed.push(spec.title);
  }
  for (const child of node.suites ?? []) walk(child);
}
if (pw) {
  for (const s of pw.suites ?? []) walk(s);
  if ((pw.errors ?? []).length > 0) error = pw.errors.map((e) => e.message ?? String(e)).join('\n').slice(0, 2000);
}
// Un test sauté n'est ni réussi ni échoué : il est listé à part et n'empêche pas la réussite.
for (const f of Object.values(features)) f.passed = f.total > f.skipped.length && f.failed.length === 0;
const ran = Object.values(features).filter((f) => f.total > f.skipped.length);
const sortKey = (k) => [k[0], Number(k.slice(1))];
const ordered = Object.fromEntries(Object.entries(features).sort(([a], [b]) => {
  const [x, y] = [sortKey(a), sortKey(b)];
  return x[0] === y[0] ? x[1] - y[1] : x[0] < y[0] ? -1 : 1;
}));
const report = {
  suite,
  base_url: (process.env.BASE_URL || 'http://localhost:8080').replace(/\/+$/, ''),
  date: new Date().toISOString(),
  duration_s: pw ? Math.round((pw.stats?.duration ?? 0) / 1000) : null,
  passed: error === null && ran.length > 0 && ran.every((f) => f.passed),
  tests: Object.values(features).reduce((a, f) => a + f.total, 0),
  features: ordered,
  failed_tests: Object.values(ordered).flatMap((f) => f.failed),
  skipped_tests: Object.values(ordered).flatMap((f) => f.skipped),
  ...(error ? { error } : {}),
};
const text = JSON.stringify(report, null, 2) + '\n';
fs.writeFileSync(outPath, text);
process.stdout.write(text);
process.exit(report.passed ? 0 : 1);
