import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { BASE_URL, DATA_DIR, LIVRAISON, MAIL_KEY, MAIL_URL, SUITE_DIR, sleep } from './env';

/**
 * Pilotage d'une livraison par son run.sh. Le processus est le chef de son propre groupe ; son
 * numéro est gardé dans un fichier, car Playwright change de processus après un échec.
 */
const PID_FILE = path.join(SUITE_DIR, 'test-results', 'livraison.pid');
const LOG_FILE = path.join(SUITE_DIR, 'test-results', 'livraison.log');

const environment = () => ({
  ...process.env, PORT: new URL(BASE_URL).port || '80', MAIL_KEY, MAIL_URL,
});

export async function answers(): Promise<boolean> {
  try {
    await fetch(`${BASE_URL}/login`, { redirect: 'manual', signal: AbortSignal.timeout(3_000) });
    return true;
  } catch {
    return false;
  }
}

export async function importer(): Promise<void> {
  const out = fs.openSync(LOG_FILE, 'a');
  const code = await new Promise<number | null>((resolve, reject) => {
    const p = spawn(path.join(LIVRAISON, 'run.sh'), ['import', DATA_DIR], { cwd: LIVRAISON, env: environment(), stdio: ['ignore', out, out] });
    p.on('error', reject);
    p.on('exit', resolve);
  });
  fs.closeSync(out);
  if (code !== 0) throw new Error(`run.sh import a rendu ${code} (voir ${LOG_FILE})`);
}

export async function demarrer(): Promise<void> {
  const out = fs.openSync(LOG_FILE, 'a');
  const p = spawn(path.join(LIVRAISON, 'run.sh'), ['start'], { cwd: LIVRAISON, env: environment(), stdio: ['ignore', out, out], detached: true });
  fs.closeSync(out);
  if (!p.pid) throw new Error('run.sh start ne se lance pas');
  p.unref();
  fs.writeFileSync(PID_FILE, String(p.pid));
  const deadline = Date.now() + Number(process.env.TARGET_WAIT_MS || 120_000);
  while (!(await answers())) {
    if (p.exitCode !== null) throw new Error(`run.sh start s'est arrêté (code ${p.exitCode}, voir ${LOG_FILE})`);
    if (Date.now() > deadline) throw new Error(`l'application ne répond pas sur ${BASE_URL} (voir ${LOG_FILE})`);
    await sleep(250);
  }
}

/** Arrêt propre : SIGTERM au groupe, 30 secondes, puis SIGKILL. */
export async function arreter(): Promise<void> {
  if (!fs.existsSync(PID_FILE)) return;
  const pid = Number(fs.readFileSync(PID_FILE, 'utf8'));
  const signal = (s: NodeJS.Signals | 0) => {
    try {
      process.kill(-pid, s);
      return true;
    } catch {
      return false;
    }
  };
  if (Number.isInteger(pid) && pid > 1 && signal('SIGTERM')) {
    const deadline = Date.now() + 30_000;
    while (signal(0) && Date.now() < deadline) await sleep(100);
    if (signal(0)) signal('SIGKILL');
  }
  fs.rmSync(PID_FILE, { force: true });
  const deadline = Date.now() + 15_000;
  while (await answers()) {
    if (Date.now() > deadline) throw new Error(`un processus répond encore sur ${BASE_URL} après l'arrêt de la livraison`);
    await sleep(250);
  }
}
