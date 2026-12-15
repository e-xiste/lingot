import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { BASE_URL, LIVRAISON, MAIL_CONTROL, MAIL_PORT, SUITE_DIR, sleep } from './env';
import { answers, arreter, demarrer, importer } from './livraison';

/** Lance le bouchon du service e-mail dans son propre processus : il survit aux échecs de test. */
async function startMailStub(): Promise<number> {
  const p = spawn(process.execPath, [path.join(SUITE_DIR, 'tools/bouchon-mail'), '--port', String(MAIL_PORT), '--control', MAIL_CONTROL], {
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  await new Promise<void>((resolve, reject) => {
    p.stdout!.once('data', () => resolve());
    p.once('exit', (code) => reject(new Error(`le bouchon du service e-mail ne démarre pas sur le port ${MAIL_PORT} (code ${code}) ; libérer le port, ou changer MAIL_PORT et la variable MAIL_URL de l'application`)));
  });
  return p.pid!;
}

/**
 * Lance le bouchon, démarre la livraison si la suite la pilote, et vérifie une fois que la cible
 * répond. Sinon on pose un drapeau, et chaque test échoue aussitôt (le rapport reste lisible).
 */
export default async function globalSetup(): Promise<void> {
  fs.mkdirSync(path.join(SUITE_DIR, 'test-results'), { recursive: true });
  process.env.ACCEPTANCE_MAIL_PID = String(await startMailStub());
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
