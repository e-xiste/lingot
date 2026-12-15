// Trouve Playwright sans l'installer une seconde fois : celui de la suite d'acceptation
// (acceptance/node_modules), dans ce dépôt ou dans le dépôt principal d'un worktree.
// PLAYWRIGHT_DIR donne un autre dossier node_modules.
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, '..', '..', '..');

export function chromium() {
  const dirs = [];
  if (process.env.PLAYWRIGHT_DIR) dirs.push(process.env.PLAYWRIGHT_DIR);
  dirs.push(path.join(repo, 'acceptance', 'node_modules'));
  try {
    const common = execFileSync('git', ['-C', repo, 'rev-parse', '--path-format=absolute', '--git-common-dir'], { encoding: 'utf8' }).trim();
    dirs.push(path.join(path.dirname(common), 'acceptance', 'node_modules'));
  } catch {}
  for (const dir of dirs) {
    if (!fs.existsSync(path.join(dir, '@playwright', 'test'))) continue;
    return createRequire(path.join(dir, 'x.js'))('@playwright/test').chromium;
  }
  throw new Error(`Playwright introuvable (cherché dans : ${dirs.join(', ')}). Lancer « npm ci » dans acceptance/, ou donner PLAYWRIGHT_DIR.`);
}
