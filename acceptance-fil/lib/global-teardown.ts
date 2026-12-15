import fs from 'node:fs';
import { LIVRAISON, MAIL_CONTROL } from './env';
import { arreter } from './livraison';

/** Fin de lancement : arrête le bouchon, et la livraison si la suite l'a démarrée. */
export default async function globalTeardown(): Promise<void> {
  try {
    if (process.env.SLOW === '1' && LIVRAISON) await arreter();
  } finally {
    const pid = Number(process.env.ACCEPTANCE_MAIL_PID);
    if (pid > 1) process.kill(pid, 'SIGTERM');
    fs.rmSync(MAIL_CONTROL, { force: true });
  }
}
