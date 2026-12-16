import fs from 'node:fs';
import path from 'node:path';
import { BASE_URL, LIVRAISON, SUITE_DIR, sleep } from './env';
import { answers, arreter, demarrer, importer } from './livraison';

/**
 * Démarre la livraison si la suite la pilote, et vérifie une fois que la cible répond.
 * Sinon on pose un drapeau, et chaque test échoue aussitôt (le rapport reste lisible).
 */
export default async function globalSetup(): Promise<void> {
  fs.mkdirSync(path.join(SUITE_DIR, 'test-results'), { recursive: true });
  delete process.env.ACCEPTANCE_TARGET_DOWN;
  if (process.env.SLOW === '1' && LIVRAISON) {
    await arreter();
    if (await answers()) throw new Error(`une application répond déjà sur ${BASE_URL} : l'arrêter, la suite démarre elle-même la livraison`);
    await importer();
    await demarrer();
    return;
  }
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
