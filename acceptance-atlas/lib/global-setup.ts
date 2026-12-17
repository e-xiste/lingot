import fs from 'node:fs';
import path from 'node:path';
import { BASE_URL, SUITE_DIR, sleep } from './env';

async function answers(): Promise<boolean> {
  try {
    const res = await fetch(`${BASE_URL}/`, { redirect: 'manual', signal: AbortSignal.timeout(5_000) });
    await res.arrayBuffer();
    return true;
  } catch {
    return false;
  }
}

/** Vérifie une fois que la cible répond ; sinon chaque test échoue aussitôt (le rapport reste lisible). */
export default async function globalSetup(): Promise<void> {
  fs.mkdirSync(path.join(SUITE_DIR, 'test-results'), { recursive: true });
  delete process.env.ACCEPTANCE_TARGET_DOWN;
  const deadline = Date.now() + Number(process.env.TARGET_WAIT_MS || 2_000);
  while (!(await answers())) {
    if (Date.now() >= deadline) {
      process.env.ACCEPTANCE_TARGET_DOWN = 'aucune réponse';
      process.stderr.write(`[acceptance] cible injoignable : ${BASE_URL}\n`);
      return;
    }
    await sleep(250);
  }
}
