import { LIVRAISON } from './env';
import { arreter } from './livraison';

/** Fin de lancement : arrête la livraison si la suite l'a démarrée. */
export default async function globalTeardown(): Promise<void> {
  if (process.env.SLOW === '1' && LIVRAISON) await arreter();
}
