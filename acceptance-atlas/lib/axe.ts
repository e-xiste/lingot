import { createRequire } from 'node:module';
import path from 'node:path';
import type { Page } from '@playwright/test';
import { SUITE_DIR } from './env';

/**
 * axe-core par @axe-core/playwright. Deux installations sont admises (voir README) : `npm ci` dans ce
 * dossier (node_modules/), ou les dépendances de la suite Todo liées par run.sh et axe seul installé dans
 * axe_modules/.
 */
type Violation = { id: string; impact?: string | null; help: string; nodes: { target: unknown[]; failureSummary?: string }[] };
type Builder = { withTags(t: string[]): Builder; analyze(): Promise<{ violations: Violation[] }> };
type AxeBuilderCtor = new (o: { page: Page }) => Builder;
function load(): AxeBuilderCtor {
  const req = createRequire(path.join(SUITE_DIR, 'package.json'));
  for (const from of [SUITE_DIR, path.join(SUITE_DIR, 'axe_modules')]) {
    try {
      const m = req(req.resolve('@axe-core/playwright', { paths: [from] }));
      return (m.default ?? m.AxeBuilder ?? m) as AxeBuilderCtor;
    } catch {}
  }
  throw new Error('@axe-core/playwright introuvable : « npm ci » dans acceptance-atlas, ou laisser run.sh l\'installer dans axe_modules/');
}

/** Violations WCAG 2.1 A et AA d'impact serious ou critical, en lignes lisibles. */
export async function seriousViolations(page: Page): Promise<string[]> {
  const AxeBuilder = load();
  const res = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa']).analyze();
  return res.violations
    .filter((v: Violation) => v.impact === 'serious' || v.impact === 'critical')
    .map((v: Violation) => `${v.id} (${v.impact}) : ${v.help} — ${v.nodes.slice(0, 3).map((n) => JSON.stringify(n.target)).join(', ')}${v.nodes.length > 3 ? ` et ${v.nodes.length - 3} autre(s)` : ''}`);
}
