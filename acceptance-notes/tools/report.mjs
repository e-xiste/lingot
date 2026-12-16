#!/usr/bin/env node
// Agrège le rapport JSON de Playwright en un rapport par fonctionnalité.
//   report.mjs <suite> <playwright.json> <report.json> <code de sortie de Playwright>
import fs from 'node:fs';

const [suite, pwPath, outPath, pwExit] = process.argv.slice(2);
const seq = (letter, n) => Array.from({ length: n }, (_, i) => `${letter}${i + 1}`);
const GROUPS = {
  functional: seq('F', 11), security: seq('S', 8), concurrence: seq('C', 4), slow: seq('L', 2), volume: seq('V', 1),
};
GROUPS.all = [...GROUPS.functional, ...GROUPS.security, ...GROUPS.concurrence];
const wanted = GROUPS[suite] ?? [];

const features = Object.fromEntries(wanted.map((f) => [f, { passed: false, total: 0, failed: [], skipped: [] }]));
let error = null;
let pw = null;
try {
  pw = JSON.parse(fs.readFileSync(pwPath, 'utf8'));
} catch (e) {
  error = `rapport Playwright illisible (${e.message}) ; code de sortie ${pwExit}`;
}

function walk(node) {
  for (const spec of node.specs ?? []) {
    const m = /^([FSCLV]\d+)-\d+\s/.exec(spec.title);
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
const ran = Object.values(features).filter((f) => f.total === 0 || f.total > f.skipped.length);
const report = {
  suite,
  base_url: (process.env.BASE_URL || 'http://localhost:8080').replace(/\/+$/, ''),
  date: new Date().toISOString(),
  duration_s: pw ? Math.round((pw.stats?.duration ?? 0) / 1000) : null,
  passed: error === null && ran.length > 0 && ran.every((f) => f.passed),
  features,
  failed_tests: Object.values(features).flatMap((f) => f.failed),
  skipped_tests: Object.values(features).flatMap((f) => f.skipped),
  ...(error ? { error } : {}),
};
const text = JSON.stringify(report, null, 2) + '\n';
fs.writeFileSync(outPath, text);
process.stdout.write(text);
process.exit(report.passed ? 0 : 1);
